//! Explicit, built-in WIC JPEG codecs. No format discovery or third-party
//! imaging components. These interfaces are confined to the worker apartment.
use super::Raster;
use mirelle_core::{Code, FILE_BYTES, Result, checked_buffer};

use windows::{
    Win32::{
        Graphics::Imaging::*,
        System::{
            Com::{StructuredStorage::*, *},
            Variant::{VARIANT, VT_R4, VT_UI1},
        },
        UI::Shell::SHCreateMemStream,
    },
    core::{PWSTR, Result as Win},
};

struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|_| Code::Codec)?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub(super) fn decode(
    bytes: &[u8],
    full_width: u32,
    full_height: u32,
    region: super::raster::Region,
) -> Result<Raster> {
    let super::raster::Region {
        x,
        y,
        width,
        height,
    } = region;
    let rect = WICRect {
        X: x as i32,
        Y: y as i32,
        Width: width as i32,
        Height: height as i32,
    };
    let _com = Apartment::new()?;
    let stride = width.checked_mul(3).ok_or(Code::ImageLimit)?;
    let len = checked_buffer(width, height, stride, 3, usize::MAX)?;
    let mut out = vec![0; len];
    // SAFETY: the input stream remains alive until the frame and decoder
    // have been released. WIC receives the exact size of the checked slice.
    let ok = (|| unsafe {
        let stream = SHCreateMemStream(Some(bytes)).ok_or_else(windows::core::Error::empty)?;
        let decoder: IWICBitmapDecoder =
            CoCreateInstance(&CLSID_WICJpegDecoder, None, CLSCTX_INPROC_SERVER)?;
        decoder.Initialize(&stream, WICDecodeMetadataCacheOnDemand)?;
        if decoder.GetFrameCount()? != 1 {
            return Ok(false);
        }
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if (w, h) != (full_width, full_height) {
            return Ok(false);
        }
        if frame.GetPixelFormat()? == GUID_WICPixelFormat24bppBGR {
            frame.CopyPixels(&rect, stride, &mut out)?;
        } else {
            let converter: IWICFormatConverter =
                CoCreateInstance(&CLSID_WICDefaultFormatConverter, None, CLSCTX_INPROC_SERVER)?;
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat24bppBGR,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            converter.CopyPixels(&rect, stride, &mut out)?;
        }
        Win::Ok(true)
    })()
    .map_err(|_| Code::Codec)?;
    if !ok {
        return Err(Code::Invalid);
    }
    Ok(Raster {
        width,
        height,
        channels: 3,
        blue_first: true,
        key: None,
        bytes: out,
    })
}

fn properties(bag: &IPropertyBag2, q: u8) -> Win<()> {
    let mut quality: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
    let mut sample: Vec<u16> = "JpegYCrCbSubsampling\0".encode_utf16().collect();
    let props = [
        PROPBAG2 {
            pstrName: PWSTR(quality.as_mut_ptr()),
            vt: VT_R4,
            ..Default::default()
        },
        PROPBAG2 {
            pstrName: PWSTR(sample.as_mut_ptr()),
            vt: VT_UI1,
            ..Default::default()
        },
    ];
    let values = [
        VARIANT::from(q as f32 / 100.0),
        VARIANT::from(WICJpegYCrCbSubsampling420.0 as u8),
    ];
    // The property bag consumes the two matching arrays synchronously.
    unsafe { bag.Write(2, props.as_ptr(), values.as_ptr()) }
}

fn encode_wic(r: &Raster, quality: u8) -> Result<Vec<u8>> {
    if !(1..=100).contains(&quality) || !r.blue_first || r.channels != 3 {
        return Err(Code::Quality);
    }
    r.check()?;
    let _com = Apartment::new()?;
    // SAFETY: all interfaces are local to the COM apartment. Pixel storage
    // is immutably borrowed through WritePixels and the frame is committed
    // before the encoder and bounded seek/read of the final stream.
    (|| unsafe {
        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
        let encoder: IWICBitmapEncoder =
            CoCreateInstance(&CLSID_WICJpegEncoder, None, CLSCTX_INPROC_SERVER)?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut bag) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut bag)?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        let bag = bag.ok_or_else(windows::core::Error::empty)?;
        properties(&bag, quality)?;
        frame.Initialize(&bag)?;
        frame.SetSize(r.width, r.height)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        if format != GUID_WICPixelFormat24bppBGR {
            return Err(windows::core::Error::empty());
        }
        frame.WritePixels(r.height, r.width * 3, &r.bytes)?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut size = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
        if !(1..=FILE_BYTES).contains(&size) {
            return Err(windows::core::Error::empty());
        }
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![0u8; size as usize];
        let mut read = 0;
        stream
            .Read(out.as_mut_ptr().cast(), size as u32, Some(&mut read))
            .ok()?;
        if u64::from(read) != size {
            return Err(windows::core::Error::empty());
        }
        Win::Ok(out)
    })()
    .map_err(|_| Code::Codec)
}

/// Some WIC implementations report success while silently using one default
/// quantization table (notably Wine 10). Check the actual DQT markers of a
/// small constant probe before encoding a user image. Never change the
/// worker's privileges or leave its job if this capability is absent.
fn honors_quality() -> Result<bool> {
    static CHECK: std::sync::OnceLock<Result<bool>> = std::sync::OnceLock::new();
    *CHECK.get_or_init(|| {
        let sample = Raster {
            width: 16,
            height: 16,
            channels: 3,
            blue_first: true,
            key: None,
            bytes: vec![127; 16 * 16 * 3],
        };
        let low = super::jpeg::quantization(&encode_wic(&sample, 1)?)?;
        let high = super::jpeg::quantization(&encode_wic(&sample, 100)?)?;
        Ok(low != high)
    })
}

pub(super) fn encode(r: &Raster, quality: u8) -> Result<Vec<u8>> {
    if honors_quality()? {
        encode_wic(r, quality)
    } else {
        super::jpeg::software_encode(r, quality)
    }
}

#[cfg(test)]
#[test]
fn encoder_capability_is_measured() {
    let native = honors_quality().unwrap();
    println!("WIC responds to ImageQuality: {native}");
    if std::env::var_os("MIRELLE_REQUIRE_NATIVE_WIC").is_some() {
        assert!(native);
    }
}
