//! Reading and writing pictures with the codecs of Windows.

use flitbar_core::language::fill;
use flitbar_core::tools::fit;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat1bppIndexed,
    GUID_WICPixelFormat2bppIndexed, GUID_WICPixelFormat4bppIndexed, GUID_WICPixelFormat8bppIndexed,
    GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameDecode,
    IWICBitmapSource, IWICColorContext, IWICImagingFactory, IWICPixelFormatInfo2, WICBitmapCacheOnLoad,
    WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapInterpolationModeHighQualityCubic,
    WICBitmapPaletteTypeCustom, WICBitmapTransformFlipHorizontal, WICBitmapTransformOptions, WICBitmapTransformRotate0,
    WICBitmapTransformRotate90, WICBitmapTransformRotate180, WICBitmapTransformRotate270,
    WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, IPropertyBag2, PROPBAG2, PROPVARIANT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream, STATFLAG_NONAME, STREAM_SEEK_SET};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{HRESULT, HSTRING, Interface, PWSTR, Result, w};

use crate::catalog::Pixels;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
}

pub struct Encoded {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

const QUALITY: f32 = 0.85;
/// Windows has no codec for the file.
const NO_CODEC: [HRESULT; 2] = [HRESULT(0x8898_2F50_u32 as i32), HRESULT(0x8898_2F07_u32 as i32)];

/// Reads a picture upright and in the usual colours, and writes it again with at most `most` pixels on a side.
///
/// COM has to be initialised on this thread.
pub fn convert(path: &str, format: Format, most: u32) -> std::result::Result<Encoded, String> {
    // SAFETY: the pointers inside live through their calls, and the caller initialised COM.
    unsafe { encode(path, format, most) }.map_err(|error| {
        let name = flitbar_core::tools::split(path).1;
        let apple = ["heic", "heif"].contains(&flitbar_core::tools::extension(path).as_str());
        match error.code() {
            code if NO_CODEC.contains(&code) && apple => {
                fill("{}: install the free HEIF Image Extensions from the Microsoft Store first", &[&name])
            }
            code if NO_CODEC.contains(&code) => fill("{}: Windows cannot read this kind of picture", &[&name]),
            _ => format!("{name}: {}", error.message()),
        }
    })
}

/// Packs a picture from memory without loss. COM has to be initialised on this thread.
pub fn pack(pixels: &Pixels) -> Result<Vec<u8>> {
    // SAFETY: the bitmap copies the pixels, which have the size of the picture.
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let (width, height) = (pixels.width, pixels.height);
        let form = &GUID_WICPixelFormat32bppPBGRA;
        let bitmap = factory.CreateBitmapFromMemory(width, height, form, width * 4, &pixels.data)?;
        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut target, mut options) = (None, None);
        encoder.CreateNewFrame(&mut target, &mut options)?;
        let Some(target) = target else { return Err(windows::core::Error::empty()) };
        target.Initialize(options.as_ref())?;
        target.SetSize(width, height)?;
        target.SetPixelFormat(&mut GUID_WICPixelFormat32bppBGRA.clone())?;
        target.WriteSource(&bitmap, std::ptr::null())?;
        target.Commit()?;
        encoder.Commit()?;
        read_all(&stream)
    }
}

/// The other way round.
pub fn unpack(png: &[u8]) -> Result<Pixels> {
    // SAFETY: the stream is a copy of the bytes.
    let stream = unsafe { SHCreateMemStream(Some(png)) }.ok_or_else(windows::core::Error::empty)?;
    decode(&stream)
}

/// Reads the first picture of a stream. COM has to be initialised on this thread.
pub fn decode(stream: &IStream) -> Result<Pixels> {
    // SAFETY: the buffer has the size of the picture.
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromStream(stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &decoder.GetFrame(0)?,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&mut width, &mut height)?;
        let mut data = vec![0; width as usize * height as usize * 4];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut data)?;
        Ok(Pixels { width, height, data })
    }
}

unsafe fn encode(path: &str, format: Format, most: u32) -> Result<Encoded> {
    // SAFETY: see `convert`.
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let path = HSTRING::from(path);
        let decoder = factory.CreateDecoderFromFilename(&path, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let transparent = format == Format::Png && has_transparency(&factory, &frame)?;

        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let (wide, high) = fit(width, height, most);
        let mut source: IWICBitmapSource = frame.cast()?;
        if (wide, high) != (width, height) {
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&source, wide, high, WICBitmapInterpolationModeHighQualityCubic)?;
            source = scaler.cast()?;
        }
        let source = usual_colours(&factory, &frame, &source)?;
        // Turning reads the lines in another order, which would decode the file again for each of them.
        let bitmap = factory.CreateBitmapFromSource(&source, WICBitmapCacheOnLoad)?;
        let turned = factory.CreateBitmapFlipRotator()?;
        turned.Initialize(&bitmap, upright(&frame))?;
        turned.GetSize(&mut width, &mut height)?;

        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
        let container = if format == Format::Png { GUID_ContainerFormatPng } else { GUID_ContainerFormatJpeg };
        let encoder = factory.CreateEncoder(&container, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut target, mut options) = (None, None);
        encoder.CreateNewFrame(&mut target, &mut options)?;
        let Some(target) = target else { return Err(windows::core::Error::empty()) };
        if let (Format::Jpeg, Some(options)) = (format, &options) {
            set_quality(options)?;
        }
        target.Initialize(options.as_ref())?;
        target.SetSize(width, height)?;
        let bytes_per_pixel = if transparent { 4 } else { 3 };
        let mut pixels = if transparent { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
        target.SetPixelFormat(&mut pixels)?;

        // In parts, so a large photo is not in memory three times.
        const LINES: u32 = 128;
        let mut buffer = vec![0u8; (width * 4 * LINES.min(height)) as usize];
        let mut solid = Vec::with_capacity(buffer.len() / 4 * 3);
        let mut top = 0;
        while top < height {
            let lines = LINES.min(height - top);
            let area = WICRect { X: 0, Y: top as i32, Width: width as i32, Height: lines as i32 };
            let part = &mut buffer[..(width * 4 * lines) as usize];
            turned.CopyPixels(&area, width * 4, part)?;
            let data: &[u8] = if transparent {
                part
            } else {
                on_white(part, &mut solid);
                &solid
            };
            target.WritePixels(lines, width * bytes_per_pixel, data)?;
            top += lines;
        }
        target.Commit()?;
        encoder.Commit()?;
        Ok(Encoded { bytes: read_all(&stream)?, width, height })
    }
}

/// What is transparent becomes white, as on paper.
fn on_white(pixels: &[u8], solid: &mut Vec<u8>) {
    solid.clear();
    for pixel in pixels.as_chunks::<4>().0 {
        let alpha = u32::from(pixel[3]);
        solid.extend(
            pixel[..3].iter().map(|&value| ((u32::from(value) * alpha + 255 * (255 - alpha) + 127) / 255) as u8),
        );
    }
}

unsafe fn has_transparency(factory: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Result<bool> {
    // SAFETY: plain COM calls on live objects.
    unsafe {
        let format = frame.GetPixelFormat()?;
        // One of the colours in the palette may be transparent.
        let indexed = [
            GUID_WICPixelFormat1bppIndexed,
            GUID_WICPixelFormat2bppIndexed,
            GUID_WICPixelFormat4bppIndexed,
            GUID_WICPixelFormat8bppIndexed,
        ];
        let info: IWICPixelFormatInfo2 = factory.CreateComponentInfo(&format)?.cast()?;
        Ok(indexed.contains(&format) || info.SupportsTransparency()?.as_bool())
    }
}

/// Phones save in larger colour spaces than most programs expect. Without this their photos look pale.
unsafe fn usual_colours(
    factory: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
    source: &IWICBitmapSource,
) -> Result<IWICBitmapSource> {
    // SAFETY: the array holds as many contexts as Windows is told.
    unsafe {
        let mut count = 0;
        let mut contexts = [Some(factory.CreateColorContext()?)];
        let known = frame.GetColorContexts(&mut contexts, &mut count).is_ok() && count > 0;
        if known && let [Some(from)] = &contexts {
            let usual: IWICColorContext = factory.CreateColorContext()?;
            usual.InitializeFromExifColorSpace(1)?;
            let transform = factory.CreateColorTransformer()?;
            if transform.Initialize(source, from, &usual, &GUID_WICPixelFormat32bppBGRA).is_ok() {
                return transform.cast();
            }
        }
        let converter = factory.CreateFormatConverter()?;
        let (format, dither) = (&GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone);
        converter.Initialize(source, format, dither, None, 0.0, WICBitmapPaletteTypeCustom)?;
        converter.cast()
    }
}

/// How the picture has to be turned, from what the camera noted.
unsafe fn upright(frame: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    // SAFETY: the out pointer is valid for the call.
    let orientation = unsafe {
        let mut value = PROPVARIANT::default();
        frame
            .GetMetadataQueryReader()
            .and_then(|reader| reader.GetMetadataByName(w!("System.Photo.Orientation"), &mut value))
            .ok()
            .and_then(|()| u16::try_from(&value).ok())
    };
    let flip = |turn: WICBitmapTransformOptions| WICBitmapTransformOptions(turn.0 | WICBitmapTransformFlipHorizontal.0);
    match orientation {
        Some(2) => WICBitmapTransformFlipHorizontal,
        Some(3) => WICBitmapTransformRotate180,
        Some(4) => flip(WICBitmapTransformRotate180),
        Some(5) => flip(WICBitmapTransformRotate270),
        Some(6) => WICBitmapTransformRotate90,
        Some(7) => flip(WICBitmapTransformRotate90),
        Some(8) => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

unsafe fn set_quality(options: &IPropertyBag2) -> Result<()> {
    let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
    let property = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
    // SAFETY: the name lives through the call.
    unsafe { options.Write(1, &property, &VARIANT::from(QUALITY)) }
}

unsafe fn read_all(stream: &IStream) -> Result<Vec<u8>> {
    // SAFETY: the buffer has the size of the stream, and all out pointers are valid.
    unsafe {
        let mut state = Default::default();
        stream.Stat(&mut state, STATFLAG_NONAME)?;
        let mut bytes = vec![0u8; state.cbSize as usize];
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut read = 0;
        stream.Read(bytes.as_mut_ptr().cast(), bytes.len() as u32, Some(&mut read)).ok()?;
        bytes.truncate(read as usize);
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn transparency_turns_white() {
        let mut solid = Vec::new();
        super::on_white(&[10, 20, 30, 255, 10, 20, 30, 0, 0, 0, 0, 128], &mut solid);
        assert_eq!(solid, [10, 20, 30, 255, 255, 255, 127, 127, 127]);
    }
}
