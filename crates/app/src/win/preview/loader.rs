//! ファイルの読み込みと, WIC / WinRTで描く画像の準備.

use super::{Bitmap, Content, Item, Part, WM_READY};
use crate::win::{box_folder::BoxDrive, util::wide_os};
use std::fs::File;
use std::io::{self, BufReader, Seek};
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::sync::atomic::{AtomicUsize, Ordering};
use tana_core::listing::{size_text, Attributes};
use tana_core::preview::{self, Kind, Workbook};
use windows::core::{Error, HSTRING, PCWSTR};
use windows::Data::Pdf::PdfDocument;
use windows::Storage::{Streams::InMemoryRandomAccessStream, StorageFile};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM, GENERIC_READ};
use windows::Win32::Graphics::{Gdi::*, Imaging::*};
use windows::Win32::System::Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER};
use windows::Win32::System::WinRT::{
    CreateStreamOverRandomAccessStream, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
};
use windows::Win32::UI::{Shell::SHCreateMemStream, WindowsAndMessaging::PostMessageW};
use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};

type ReadResult<T> = Result<T, Box<dyn std::error::Error>>;
static IMAGE_READ: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub generation: usize,
    pub index: usize,
}

pub(super) struct Loader {
    pub requests: mpsc::Sender<Request>,
    pub replies: mpsc::Receiver<(Request, Content)>,
    pub latest: Arc<AtomicUsize>,
}

impl Loader {
    pub fn start(hwnd: HWND, item: Item, first: Request) -> io::Result<Self> {
        let hwnd = hwnd.0 as usize;
        let (requests, work) = mpsc::channel();
        let (send, replies) = mpsc::channel();
        let latest = Arc::new(AtomicUsize::new(first.generation));
        let worker_latest = latest.clone();
        std::thread::Builder::new().name("tana-preview".into()).spawn(move || {
            let hwnd = HWND(hwnd as *mut _);
            let publish = |request: Request, content: Content| {
                send.send((request, content)).is_ok()
                    && unsafe { PostMessageW(Some(hwnd), WM_READY, WPARAM(request.generation), LPARAM(0)).is_ok() }
            };
            // PDFとWICはこのスレッドのCOMアパートメント内で使い, こちらで解放する.
            let apartment = Apartment::new();
            let opened = {
                let _read_guard = IMAGE_READ.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner());
                if worker_latest.load(Ordering::Acquire) != first.generation
                    || super::LATEST_PREVIEW.load(Ordering::Acquire) != first.generation { return; }
                Document::open(&item, &apartment)
            };
            match opened {
                Err(error) => { publish(first, Content::Error(error.to_string())); }
                Ok(Document::Fixed(content)) => { publish(first, content); }
                Ok(mut document) => {
                    let mut request = first;
                    loop {
                        let content = {
                            let _read_guard = IMAGE_READ.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner());
                            if super::LATEST_PREVIEW.load(Ordering::Acquire) != request.generation { break; }
                            document.part(request.index)
                        };
                        if !publish(request, content) {
                            break;
                        }
                        let Ok(next) = work.recv() else { break };
                        // キーの連打で待っている間にたまった分は, 最後の行き先だけ読む.
                        request = work.try_iter().last().unwrap_or(next);
                    }
                }
            }
        })?;
        Ok(Self { requests, replies, latest })
    }
}

struct Apartment(windows::core::Result<()>);

impl Apartment {
    fn new() -> Self {
        Self(unsafe { RoInitialize(RO_INIT_MULTITHREADED) })
    }

    fn require(&self) -> windows::core::Result<()> {
        self.0.clone()
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0.is_ok() {
            unsafe { RoUninitialize() };
        }
    }
}

enum Document {
    Fixed(Content),
    Pdf { document: PdfDocument, count: usize },
    Excel { workbook: Workbook<BufReader<File>>, names: Arc<[String]> },
}

impl Document {
    fn open(item: &Item, apartment: &Apartment) -> ReadResult<Self> {
        let path = &item.path;
        let (attributes, size) = match item.listing {
            Some(info) => info,
            None => {
                // ポケットの項目は行に属性を持たない. データを開く前に属性だけ調べる.
                let wide = wide_os(path.as_os_str());
                let mut data = WIN32_FIND_DATAW::default();
                let handle = unsafe { FindFirstFileW(PCWSTR(wide.as_ptr()), &mut data)? };
                let _ = unsafe { FindClose(handle) };
                let size = (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow);
                (Attributes::from_windows_bits(data.dwFileAttributes), size)
            }
        };
        if attributes.directory {
            return Err(io::Error::other("The file is now a folder.").into());
        }
        let mut office = None;
        let kind = preview::kind(path, attributes, || {
            let mut file = File::open(path)?;
            let encrypted = preview::encrypted_header(&mut file)?;
            file.rewind()?;
            office = Some(BufReader::new(file));
            Ok(encrypted)
        })?;
        let office_file = || office.ok_or_else(|| io::Error::other("Missing Office file"));
        let content = match kind {
            Kind::Image => {
                apartment.require()?;
                Content::Image(image_file(path)?)
            }
            Kind::Pdf => {
                apartment.require()?;
                let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
                let document = PdfDocument::LoadFromFileAsync(&file)?.join()?;
                let count = document.PageCount()? as usize;
                if count == 0 {
                    return Err(io::Error::other("The PDF has no pages.").into());
                }
                return Ok(Self::Pdf { document, count });
            }
            Kind::Xlsx => {
                let workbook = Workbook::open(office_file()?)?;
                let names = Arc::from(workbook.sheet_names());
                return Ok(Self::Excel { workbook, names });
            }
            Kind::Pptx => {
                let image = match preview::thumbnail(office_file()?)? {
                    Some(bytes) => {
                        apartment.require()?;
                        let stream = unsafe { SHCreateMemStream(Some(&bytes)) }.ok_or_else(Error::from_thread)?;
                        Some(image_stream(&stream)?)
                    }
                    None => None,
                };
                Content::PowerPoint(image)
            }
            Kind::Label(app) => Content::Label(app),
            Kind::Online => {
                let in_box = BoxDrive::discover().is_some_and(|drive| drive.contains(path));
                let size = size_text(size);
                Content::Online { in_box, size }
            }
            Kind::None => Content::Unsupported,
        };
        Ok(Self::Fixed(content))
    }

    fn part(&mut self, index: usize) -> Content {
        match self {
            Self::Pdf { document, count } => Content::Pdf {
                part: Part { index, count: *count },
                image: pdf_page(document, index as u32).map_err(|error| error.to_string()),
            },
            Self::Excel { workbook, names } => Content::Excel {
                names: names.clone(),
                index,
                sheet: workbook.read_sheet(index).map_err(|error| error.to_string()),
            },
            Self::Fixed(_) => unreachable!(),
        }
    }
}

fn pdf_page(document: &PdfDocument, index: u32) -> windows::core::Result<Bitmap> {
    let page = document.GetPage(index)?;
    let result = (|| {
        let stream = InMemoryRandomAccessStream::new()?;
        page.RenderToStreamAsync(&stream)?.join()?;
        stream.Seek(0)?;
        let stream: IStream = unsafe { CreateStreamOverRandomAccessStream(&stream)? };
        image_stream(&stream)
    })();
    let _ = page.Close();
    result
}

fn image_file(path: &Path) -> windows::core::Result<Bitmap> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let path = wide_os(path.as_os_str());
        let decoder = factory.CreateDecoderFromFilename(
            PCWSTR(path.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand,
        )?;
        image(&factory, &decoder)
    }
}

fn image_stream(stream: &IStream) -> windows::core::Result<Bitmap> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromStream(stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        image(&factory, &decoder)
    }
}

unsafe fn image(factory: &IWICImagingFactory, decoder: &IWICBitmapDecoder) -> windows::core::Result<Bitmap> {
    let frame = decoder.GetFrame(0)?;
    let (mut width, mut height) = (0, 0);
    frame.GetSize(&mut width, &mut height)?;
    let stride = width.checked_mul(4).unwrap_or(0);
    let bytes = stride.checked_mul(height).filter(|&len| len != 0).ok_or_else(|| {
        Error::new(windows::Win32::Foundation::E_INVALIDARG, "Invalid image dimensions")
    })?;
    let converter = factory.CreateFormatConverter()?;
    converter.Initialize(
        &frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.,
        WICBitmapPaletteTypeCustom,
    )?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let handle = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
    let bitmap = Bitmap { handle: handle.0 as usize, width: width as i32, height: height as i32 };
    let bits = bits.cast::<u8>();
    bits.write_bytes(0, bytes as usize);
    converter.CopyPixels(std::ptr::null(), stride, std::slice::from_raw_parts_mut(bits, bytes as usize))?;
    Ok(bitmap)
}
