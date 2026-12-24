//! Windows draws the page (Windows.Data.Pdf, since Windows 10).
use super::Page;
use iced::widget::image::Handle;
use std::{fs, path::Path};
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
};

pub fn page(path: &Path, at: u32, wide: u32) -> Result<Page, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let (count, png) = draw(&bytes, at, wide).map_err(|e| e.message().to_string())?;
    let picture = image::load_from_memory_with_format(&png, image::ImageFormat::Png);
    let picture = picture.map_err(|e| e.to_string())?.into_rgba8();
    let (width, height) = picture.dimensions();
    Ok(Page {
        count,
        picture: Handle::from_rgba(width, height, picture.into_raw()),
    })
}
fn draw(bytes: &[u8], at: u32, wide: u32) -> windows::core::Result<(u32, Vec<u8>)> {
    // The thread may have been made ready in another way before. That is no hindrance.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let file = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&file)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    file.Seek(0)?;
    let document = PdfDocument::LoadFromStreamAsync(&file)?.get()?;
    let count = document.PageCount()?;
    let page = document.GetPage(at.min(count.saturating_sub(1)))?;
    let options = PdfPageRenderOptions::new()?;
    options.SetDestinationWidth(wide)?;
    let picture = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&picture, &options)?
        .get()?;
    let size = picture.Size()? as u32;
    let reader = DataReader::CreateDataReader(&picture.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.get()?;
    let mut png = vec![0; size as usize];
    reader.ReadBytes(&mut png)?;
    Ok((count, png))
}
