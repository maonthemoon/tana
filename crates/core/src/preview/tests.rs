use super::*;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const BOOK: &str = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
    <sheets><sheet name="見積" sheetId="2" r:id="rId2"/><sheet name="内訳" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;

const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
    <Relationship Id="rId1" Target="/xl/worksheets/first.xml"/>
    <Relationship Id="rId2" Target="worksheets/second.xml"/>
</Relationships>"#;

fn archive(entries: &[(&str, &[u8])]) -> Cursor<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap()
}

#[test]
fn workbook_reads_sheets_in_workbook_order_and_preserves_cell_values() {
    let shared = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
        <si><t>未使用</t></si>
        <si><r><t>品</t></r><r><t>名</t></r><rPh sb="0" eb="1"><t>ひん</t></rPh></si>
    </sst>"#;
    let second = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
        <sheetData>
            <row r="1"><c r="A1" t="s"><v>1</v></c><c r="C1"/><c r="D1" t="inlineStr"><is><t>日本語 &amp; English</t></is></c></row>
            <row r="2"><c r="B2" s="3"><v>2.000</v></c><c r="C2" t="b"><v>1</v></c><c r="D2" t="b"><v>0</v></c></row>
            <row r="4"><c r="A4"><f>SUM(B2,3)</f><v>5</v></c><c r="B4" t="str"><f>"cached"</f><v>cached</v></c></row>
        </sheetData>
    </worksheet>"#;
    let first = r#"<worksheet><sheetData><row><c t="inlineStr"><is><r><t>内</t></r><r><t>訳</t></r></is></c></row></sheetData></worksheet>"#;
    let file = archive(&[
        ("xl/workbook.xml", BOOK.as_bytes()),
        ("xl/_rels/workbook.xml.rels", RELS.as_bytes()),
        ("xl/sharedStrings.xml", shared.as_bytes()),
        ("xl/worksheets/first.xml", first.as_bytes()),
        ("xl/worksheets/second.xml", second.as_bytes()),
    ]);
    let mut book = Workbook::open(file).unwrap();
    assert_eq!(book.sheet_names(), ["見積", "内訳"]);
    assert_eq!(
        book.read_sheet(0).unwrap(),
        Sheet::Cells(vec![
            vec![Cell::Text("品名".into()), Cell::Empty, Cell::Empty, Cell::Text("日本語 & English".into())],
            vec![Cell::Empty, Cell::Number("2.000".into()), Cell::Bool(true), Cell::Bool(false)],
            vec![],
            vec![Cell::Number("5".into()), Cell::Text("cached".into())],
        ]),
    );
    assert_eq!(book.read_sheet(1).unwrap(), Sheet::Cells(vec![vec![Cell::Text("内訳".into())]]));
}

#[test]
fn sheet_stops_at_z_and_row_200() {
    let sheet = br#"<worksheet><sheetData>
        <row r="1"><c r="Z1"><v>26</v></c><c r="AA1" t="s"><v>27</v></c><c r="AAA1"><v>703</v></c></row>
        <row r="200"><c r="A200"><v>200</v></c></row>
        <row r="201"><c r="A201" t="s"><v>201</v></c></row>
    </sheetData></worksheet>"#;
    let mut book = Workbook::open(archive(&[
        ("xl/workbook.xml", BOOK.as_bytes()),
        ("xl/_rels/workbook.xml.rels", RELS.as_bytes()),
        ("xl/worksheets/second.xml", sheet),
    ])).unwrap();
    let Sheet::Cells(rows) = book.read_sheet(0).unwrap() else {
        panic!("Expected worksheet cells");
    };
    assert_eq!(rows.len(), 200);
    assert_eq!(rows[0].len(), 26);
    assert_eq!(rows[0][25], Cell::Number("26".into()));
    assert_eq!(rows[199], [Cell::Number("200".into())]);
}

#[test]
fn workbook_limits_expanded_sheet_xml_and_can_read_other_sheets() {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, xml) in [
        ("xl/workbook.xml", BOOK),
        ("xl/_rels/workbook.xml.rels", RELS),
        ("xl/worksheets/first.xml", "<worksheet><sheetData/></worksheet>"),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("xl/worksheets/second.xml", options).unwrap();
    zip.write_all(b"<worksheet><sheetData>").unwrap();
    let whitespace = [b' '; 64 * 1024];
    for _ in 0..1024 {
        zip.write_all(&whitespace).unwrap();
    }
    zip.write_all(b"</sheetData></worksheet>").unwrap();
    let file = zip.finish().unwrap();
    assert!(file.get_ref().len() < 1024 * 1024);

    let mut book = Workbook::open(file).unwrap();
    assert_eq!(book.read_sheet(0).unwrap(), Sheet::TooLarge);
    assert_eq!(book.read_sheet(1).unwrap(), Sheet::Cells(vec![]));
}

#[test]
fn workbook_limits_expanded_shared_strings_and_returns_too_large() {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, xml) in [
        ("xl/workbook.xml", BOOK),
        ("xl/_rels/workbook.xml.rels", RELS),
        ("xl/worksheets/second.xml", r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData></worksheet>"#),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    zip.start_file("xl/sharedStrings.xml", SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).unwrap();
    zip.write_all(b"<sst>").unwrap();
    let whitespace = [b' '; 64 * 1024];
    for _ in 0..1024 { zip.write_all(&whitespace).unwrap(); }
    zip.write_all(b"</sst>").unwrap();
    let mut book = Workbook::open(zip.finish().unwrap()).unwrap();
    assert_eq!(book.read_sheet(0).unwrap(), Sheet::TooLarge);
}

#[test]
fn powerpoint_extracts_embedded_thumbnail_if_present() {
    let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0xff, 0xd9];
    let file = archive(&[("docProps/thumbnail.jpeg", &jpeg), ("ppt/presentation.xml", b"<ppt/>")]);
    assert_eq!(thumbnail(file).unwrap().as_deref(), Some(jpeg.as_slice()));
    let file = archive(&[("ppt/presentation.xml", b"<ppt/>")]);
    assert_eq!(thumbnail(file).unwrap(), None);
}

#[test]
fn extension_and_file_header_choose_the_preview() {
    let local = Attributes::default();
    for ext in ["PNG", "jpg", "JPEG", "gif", "bmp", "tif", "tiff", "ico", "webp"] {
        let file = format!("file.{ext}");
        assert_eq!(kind(Path::new(&file), local, || panic!("Unexpected header read")).unwrap(), Kind::Image);
    }
    assert_eq!(kind(Path::new("file.PDF"), local, || panic!("Unexpected header read")).unwrap(), Kind::Pdf);
    assert_eq!(kind(Path::new("file.txt"), local, || panic!("Unexpected header read")).unwrap(), Kind::None);

    for (name, ordinary, app) in [
        ("file.xlsx", Kind::Xlsx, OfficeApp::Excel),
        ("file.XLSM", Kind::Xlsx, OfficeApp::Excel),
        ("file.pptx", Kind::Pptx, OfficeApp::PowerPoint),
        ("file.docx", Kind::None, OfficeApp::Word),
    ] {
        let compound_file = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1, 0, 0];
        assert_eq!(
            kind(Path::new(name), local, || encrypted_header(compound_file.as_slice())).unwrap(),
            Kind::Label(app),
        );
        assert_eq!(kind(Path::new(name), local, || encrypted_header(&b"PK\x03\x04\x00\x00\x00\x00"[..])).unwrap(), ordinary);
    }
    assert!(!encrypted_header(&[0xd0, 0xcf, 0x11, 0xe0][..]).unwrap());
    assert!(!encrypted_header(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe0][..]).unwrap());
}

#[test]
fn offline_attributes_take_precedence_over_headers_and_extensions() {
    for bits in [0x1000, 0x40000, 0x400000] {
        for name in ["file.xlsx", "file.txt"] {
            assert_eq!(
                kind(Path::new(name), Attributes::from_windows_bits(bits), || panic!("Online-only file read")).unwrap(),
                Kind::Online,
            );
        }
    }
    assert_eq!(
        kind(Path::new("file.xlsx"), Attributes::from_windows_bits(0x20), || Ok(false)).unwrap(),
        Kind::Xlsx,
    );
}
