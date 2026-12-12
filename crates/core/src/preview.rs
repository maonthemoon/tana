//! 簡易な中身の種類の判定と, Officeファイルの読み取り.

use crate::listing::Attributes;
use roxmltree::{Document, Node};
use std::collections::HashMap;
use std::io::{self, Read, Seek};
use std::path::Path;
use zip::result::ZipError;
use zip::ZipArchive;

const SHEET_XML_LIMIT: u64 = 64 * 1024 * 1024;
const ROW_LIMIT: usize = 200;
const COLUMN_LIMIT: usize = 26;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OfficeApp {
    Excel,
    PowerPoint,
    Word,
}

impl OfficeApp {
    pub fn name(self) -> &'static str {
        match self {
            Self::Excel => "Excel",
            Self::PowerPoint => "PowerPoint",
            Self::Word => "Word",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Image,
    Pdf,
    Xlsx,
    Pptx,
    Label(OfficeApp),
    Online,
    None,
}

/// オンライン専用なら, Officeの先頭を読む関数も呼ばない.
pub fn kind(
    path: &Path,
    attributes: Attributes,
    read_header: impl FnOnce() -> io::Result<bool>,
) -> io::Result<Kind> {
    if attributes.directory {
        return Ok(Kind::None);
    }
    if attributes.online_only {
        return Ok(Kind::Online);
    }
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    let (kind, office) = match extension.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "tif" | "tiff" | "ico" | "webp" => {
            (Kind::Image, None)
        }
        "pdf" => (Kind::Pdf, None),
        "xlsx" | "xlsm" => (Kind::Xlsx, Some(OfficeApp::Excel)),
        "pptx" => (Kind::Pptx, Some(OfficeApp::PowerPoint)),
        "docx" => (Kind::None, Some(OfficeApp::Word)),
        _ => (Kind::None, None),
    };
    if let Some(app) = office {
        if read_header()? {
            return Ok(Kind::Label(app));
        }
    }
    Ok(kind)
}

pub fn encrypted_header(mut reader: impl Read) -> io::Result<bool> {
    let mut header = [0; 8];
    match reader.read_exact(&mut header) {
        Ok(()) => Ok(header == [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(error),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Number(String),
    Bool(bool),
}

#[derive(Debug, Eq, PartialEq)]
pub enum Sheet {
    Cells(Vec<Vec<Cell>>),
    TooLarge,
}

pub struct Workbook<R> {
    archive: ZipArchive<R>,
    names: Vec<String>,
    paths: Vec<String>,
    shared_strings: Option<Vec<String>>,
}

impl<R: Read + Seek> Workbook<R> {
    pub fn open(reader: R) -> io::Result<Self> {
        let mut archive = ZipArchive::new(reader)?;
        let relations = read_xml(archive.by_name("xl/_rels/workbook.xml.rels")?)?;
        let relations = parse_xml(&relations, "Relationships")?;
        let targets: HashMap<_, _> = elements(relations.root_element(), "Relationship")
            .filter(|relation| relation.attribute("TargetMode") != Some("External"))
            .filter_map(|relation| Some((relation.attribute("Id")?, relation.attribute("Target")?)))
            .collect();

        let workbook = read_xml(archive.by_name("xl/workbook.xml")?)?;
        let workbook = parse_xml(&workbook, "workbook")?;
        let sheets = elements(workbook.root_element(), "sheets")
            .next()
            .ok_or_else(|| invalid_data("Missing sheets in workbook.xml"))?;
        let mut names = Vec::new();
        let mut paths = Vec::new();
        for sheet in elements(sheets, "sheet") {
            let name = sheet
                .attribute("name")
                .ok_or_else(|| invalid_data("Missing sheet name"))?;
            let id = sheet
                .attributes()
                .find(|attr| {
                    attr.name() == "id"
                        && attr.namespace().is_some_and(|ns| ns.ends_with("/relationships"))
                })
                .ok_or_else(|| invalid_data(format!("Missing relationship for sheet {name}")))?
                .value();
            let target = targets
                .get(id)
                .ok_or_else(|| invalid_data(format!("Missing relationship {id} for sheet {name}")))?;
            names.push(name.to_owned());
            paths.push(sheet_path(target)?);
        }
        if names.is_empty() {
            return Err(invalid_data("Workbook has no sheets"));
        }
        Ok(Self {
            archive,
            names,
            paths,
            shared_strings: None,
        })
    }

    pub fn sheet_names(&self) -> &[String] {
        &self.names
    }

    pub fn read_sheet(&mut self, index: usize) -> io::Result<Sheet> {
        let path = self
            .paths
            .get(index)
            .ok_or_else(|| invalid_data("Sheet index out of range"))?;
        let file = self.archive.by_name(path)?;
        if file.size() > SHEET_XML_LIMIT {
            return Ok(Sheet::TooLarge);
        }
        let mut bytes = Vec::new();
        file.take(SHEET_XML_LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > SHEET_XML_LIMIT {
            return Ok(Sheet::TooLarge);
        }
        let xml = decode_xml(bytes)?;
        let document = Document::parse(&xml).map_err(invalid_data)?;
        let Some(data) = elements(document.root_element(), "sheetData").next() else {
            if document.root_element().tag_name().name() == "chartsheet" {
                return Ok(Sheet::Cells(Vec::new()));
            }
            return Err(invalid_data("Missing sheetData in worksheet"));
        };
        match read_rows(data, |index| self.shared_string(index)) {
            Ok(rows) => Ok(Sheet::Cells(rows)),
            Err(error) if error.to_string() == "sharedStrings.xml exceeds preview limit" => Ok(Sheet::TooLarge),
            Err(error) => Err(error),
        }
    }

    fn shared_string(&mut self, index: &str) -> io::Result<String> {
        if self.shared_strings.is_none() {
            self.shared_strings = Some(read_shared_strings(&mut self.archive)?);
        }
        index
            .parse::<usize>()
            .ok()
            .and_then(|index| self.shared_strings.as_ref()?.get(index))
            .cloned()
            .ok_or_else(|| invalid_data(format!("Invalid shared string index: {index}")))
    }
}

fn invalid_data(error: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn read_xml(mut reader: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    decode_xml(bytes)
}

fn decode_xml(bytes: Vec<u8>) -> io::Result<String> {
    let (from_bytes, body): (fn([u8; 2]) -> u16, _) = match bytes.as_slice() {
        [0xff, 0xfe, rest @ ..] => (u16::from_le_bytes, rest),
        [0xfe, 0xff, rest @ ..] => (u16::from_be_bytes, rest),
        _ => return String::from_utf8(bytes).map_err(invalid_data),
    };
    if body.len() % 2 != 0 {
        return Err(invalid_data("Incomplete UTF-16 sequence in XML"));
    }
    let units: Vec<_> = body
        .chunks_exact(2)
        .map(|pair| from_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16(&units).map_err(invalid_data)
}

fn parse_xml<'a>(xml: &'a str, root: &str) -> io::Result<Document<'a>> {
    let document = Document::parse(xml).map_err(invalid_data)?;
    if document.root_element().tag_name().name() != root {
        return Err(invalid_data(format!("Expected {root} in XML")));
    }
    Ok(document)
}

fn elements<'a, 'input>(
    node: Node<'a, 'input>,
    name: &'static str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(move |child| child.has_tag_name(name))
}

fn sheet_path(target: &str) -> io::Result<String> {
    // 関係のTargetはZIPの中の場所. 相対パスの基準はworkbook.xmlのあるxl/.
    let (mut parts, target) = match target.strip_prefix('/') {
        Some(path) => (Vec::new(), path),
        None => (vec!["xl"], target),
    };
    for part in target.split('/') {
        match part {
            "." => {}
            ".." if parts.pop().is_some() => {}
            "" | ".." => return Err(invalid_data(format!("Invalid sheet target: {target}"))),
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        return Err(invalid_data(format!("Invalid sheet target: {target}")));
    }
    Ok(parts.join("/"))
}

fn read_shared_strings(archive: &mut ZipArchive<impl Read + Seek>) -> io::Result<Vec<String>> {
    let xml = match archive.by_name("xl/sharedStrings.xml") {
        Ok(file) => {
            if file.size() > SHEET_XML_LIMIT {
                return Err(io::Error::other("sharedStrings.xml exceeds preview limit"));
            }
            let mut bytes = Vec::new();
            file.take(SHEET_XML_LIMIT + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > SHEET_XML_LIMIT {
                return Err(io::Error::other("sharedStrings.xml exceeds preview limit"));
            }
            decode_xml(bytes)?
        },
        Err(ZipError::FileNotFound) => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let document = parse_xml(&xml, "sst")?;
    Ok(elements(document.root_element(), "si").map(cell_text).collect())
}

fn cell_text(node: Node<'_, '_>) -> String {
    let mut text = String::new();
    for child in node.children() {
        if child.has_tag_name("t") {
            text.push_str(child.text().unwrap_or_default());
        } else if child.has_tag_name("r") {
            for part in elements(child, "t") {
                text.push_str(part.text().unwrap_or_default());
            }
        }
    }
    text
}

fn read_rows(
    data: Node<'_, '_>,
    mut shared_string: impl FnMut(&str) -> io::Result<String>,
) -> io::Result<Vec<Vec<Cell>>> {
    let mut rows = Vec::new();
    let mut next_row = 0;
    for row in elements(data, "row") {
        let row_index = row
            .attribute("r")
            .and_then(one_based_index)
            .unwrap_or(next_row);
        next_row = row_index.saturating_add(1);
        if row_index >= ROW_LIMIT {
            continue;
        }
        let mut next_column = 0;
        for cell in elements(row, "c") {
            let (row_index, column) = match cell.attribute("r") {
                Some(reference) => cell_position(reference)?,
                None => (row_index, next_column),
            };
            next_column = column.saturating_add(1);
            if row_index >= ROW_LIMIT || column >= COLUMN_LIMIT {
                continue;
            }
            if rows.len() <= row_index {
                rows.resize_with(row_index + 1, Vec::new);
            }
            let values = &mut rows[row_index];
            if values.len() <= column {
                values.resize(column + 1, Cell::Empty);
            }
            values[column] = read_cell(cell, &mut shared_string)?;
        }
    }
    Ok(rows)
}

fn one_based_index(number: &str) -> Option<usize> {
    number.parse::<usize>().ok()?.checked_sub(1)
}

fn cell_position(reference: &str) -> io::Result<(usize, usize)> {
    let error = || invalid_data(format!("Invalid cell reference: {reference}"));
    let split = reference.find(|c: char| c.is_ascii_digit()).ok_or_else(error)?;
    let (letters, number) = reference.split_at(split);
    if letters.is_empty() || !letters.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(error());
    }
    let column = letters.bytes().fold(0usize, |value, byte| {
        value.saturating_mul(26).saturating_add(usize::from(byte - b'A' + 1))
    }) - 1;
    Ok((one_based_index(number).ok_or_else(error)?, column))
}

fn read_cell(
    cell: Node<'_, '_>,
    shared_string: &mut impl FnMut(&str) -> io::Result<String>,
) -> io::Result<Cell> {
    let kind = cell.attribute("t").unwrap_or("n");
    if kind == "inlineStr" {
        return Ok(elements(cell, "is")
            .next()
            .map_or(Cell::Empty, |node| Cell::Text(cell_text(node))));
    }
    let Some(value) = elements(cell, "v").next().and_then(|node| node.text()) else {
        return Ok(Cell::Empty);
    };
    match kind {
        "s" => shared_string(value).map(Cell::Text),
        "n" => Ok(Cell::Number(value.to_owned())),
        "b" => match value {
            "0" | "false" => Ok(Cell::Bool(false)),
            "1" | "true" => Ok(Cell::Bool(true)),
            _ => Err(invalid_data(format!("Invalid boolean value: {value}"))),
        },
        _ => Ok(Cell::Text(value.to_owned())),
    }
}

pub fn thumbnail(reader: impl Read + Seek) -> io::Result<Option<Vec<u8>>> {
    let mut archive = ZipArchive::new(reader)?;
    let mut file = match archive.by_name("docProps/thumbnail.jpeg") {
        Ok(file) => file,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut image = Vec::new();
    file.read_to_end(&mut image)?;
    Ok(Some(image))
}

#[cfg(test)]
mod tests;
