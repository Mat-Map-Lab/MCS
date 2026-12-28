//! Windows' own video decoders (Media Foundation), so MCS bundles none. Everything here belongs to
//! the thread that made it, which holds a [`Media`] meanwhile.
//! https://learn.microsoft.com/windows/win32/medfound/microsoft-media-foundation-sdk

use mcs_ui::tr;
use std::io;
use std::mem::ManuallyDrop;
use std::sync::{Mutex, OnceLock};

use mcs_video::{VideoEnd, VideoEndReason};
use windows::Win32::Foundation::{E_ACCESSDENIED, E_NOTIMPL, RECT, S_OK};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, ISequentialStream_Impl, IStream, IStream_Impl,
    LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{Error, GUID, HRESULT, Interface, PWSTR, Ref, Result, w};
use windows_core::implement;

use super::{Codec, Picture};

/// Media Foundation counts time in these.
const PER_SECOND: f64 = 1e7;
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;

/// This thread may use Media Foundation while it holds one.
pub struct Media(());

impl Media {
    pub fn start() -> Option<Self> {
        static THERE: OnceLock<bool> = OnceLock::new();
        // SAFETY: plain calls; the DLLs are asked for before anything in them is called.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let this = Self(());
            THERE
                .get_or_init(|| {
                    let there = |name| LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).is_ok();
                    there(w!("mfplat.dll")) && there(w!("mf.dll")) && there(w!("mfreadwrite.dll")) && MFStartup(MF_VERSION, MFSTARTUP_LITE).is_ok()
                })
                .then_some(this)
        }
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        // SAFETY: the pair of the call in `start`, on the same thread.
        unsafe { CoUninitialize() }
    }
}

fn two(attributes: &IMFAttributes, key: &GUID) -> Option<(u32, u32)> {
    // SAFETY: a plain getter.
    let v = unsafe { attributes.GetUINT64(key) }.ok()?;
    Some(((v >> 32) as u32, v as u32))
}

fn video_type(subtype: &GUID) -> Result<IMFMediaType> {
    // SAFETY: plain setters on a new object.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        Ok(t)
    }
}

/// The part of the frame that is the picture: 1080 of the 1088 lines a decoder makes.
fn picture_area(t: &IMFMediaType) -> Result<RECT> {
    let (w, h) = two(t, &MF_MT_FRAME_SIZE).ok_or(Error::from(MF_E_INVALIDMEDIATYPE))?;
    let whole = RECT {
        left: 0,
        top: 0,
        right: w as i32,
        bottom: h as i32,
    };
    let mut blob = [0; size_of::<MFVideoArea>()];
    // SAFETY: the buffer is as long as said.
    if unsafe { t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut blob, None) }.is_err() {
        return Ok(whole);
    }
    // Each offset: a fraction (u16), then the whole number.
    let [_, _, x0, x1, _, _, y0, y1, w0, w1, w2, w3, h0, h1, h2, h3] = blob;
    let (x, y) = (i32::from(i16::from_le_bytes([x0, x1])), i32::from(i16::from_le_bytes([y0, y1])));
    let (aw, ah) = (i32::from_le_bytes([w0, w1, w2, w3]), i32::from_le_bytes([h0, h1, h2, h3]));
    let fits = x >= 0 && y >= 0 && aw > 0 && ah > 0 && aw <= whole.right - x && ah <= whole.bottom - y;
    Ok(if fits {
        RECT {
            left: x,
            top: y,
            right: x + aw,
            bottom: y + ah,
        }
    } else {
        whole
    })
}

/// Copy a 32-bit picture out of a buffer whose lines are `stride` apart (negative: bottom up).
fn picture(buffer: &IMFMediaBuffer, area: RECT, stride: i32, lines: usize) -> Result<Picture> {
    let bad = || Error::from(MF_E_INVALIDMEDIATYPE);
    let (w, h) = ((area.right - area.left) as usize, (area.bottom - area.top) as usize);
    let (from, step) = (area.left as usize * 4, stride.unsigned_abs() as usize);
    let mut bytes = Vec::with_capacity(w * h * 4);
    let mut data = std::ptr::null_mut();
    let mut len = 0;
    // SAFETY: the slice lives only between Lock and Unlock and is as long as Lock says.
    unsafe {
        buffer.Lock(&mut data, None, Some(&mut len))?;
        let all = std::slice::from_raw_parts(data, len as usize);
        for y in area.top as usize..area.bottom as usize {
            let line = if stride < 0 { lines - 1 - y } else { y };
            let Some(row) = all.get(line * step + from..).and_then(|r| r.get(..w * 4)) else {
                break;
            };
            bytes.extend_from_slice(row);
        }
        buffer.Unlock()?;
    }
    if bytes.len() != w * h * 4 {
        return Err(bad());
    }
    // Some converters leave the fourth byte empty, which would be see-through.
    if bytes.get(3).is_some_and(|a| *a != 255) {
        bytes.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    }
    Ok(Picture {
        size: [w, h],
        bytes,
        bgra: true,
    })
}

fn sample_of(size: u32, fill: Option<&[u8]>) -> Result<IMFSample> {
    // SAFETY: the bytes written are no more than the buffer was made for.
    unsafe {
        let buffer = MFCreateMemoryBuffer(size)?;
        if let Some(bytes) = fill {
            let mut at = std::ptr::null_mut();
            buffer.Lock(&mut at, None, None)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len().min(size as usize));
            buffer.Unlock()?;
            buffer.SetCurrentLength(size)?;
        }
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        Ok(sample)
    }
}

/// One output of a transform; none: it needs more first.
fn output(t: &IMFTransform) -> Result<Option<IMFSample>> {
    // SAFETY: the sample and the events put in the struct are taken out of it again, once.
    unsafe {
        let info = t.GetOutputStreamInfo(0)?;
        let own = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0;
        let sample = if own { None } else { Some(sample_of(info.cbSize, None)?) };
        let mut out = [MFT_OUTPUT_DATA_BUFFER {
            pSample: ManuallyDrop::new(sample),
            ..Default::default()
        }];
        let done = t.ProcessOutput(0, &mut out, &mut 0);
        let [mut out] = out;
        let sample = ManuallyDrop::take(&mut out.pSample);
        drop(ManuallyDrop::take(&mut out.pEvents));
        match done {
            Ok(()) => Ok(sample),
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Frames (H.264 and H.265: Annex B) to pictures.
pub struct Decoder {
    transform: IMFTransform,
    converter: Option<Converter>,
    newest: Option<IMFSample>,
}

impl Decoder {
    /// Fails when this PC has none for it (all but H.264 come with extensions from the
    /// Microsoft Store, most of them already installed).
    pub fn new(codec: Codec) -> Result<Self> {
        let codec = match codec {
            Codec::H264 => MFVideoFormat_H264,
            Codec::H265 => MFVideoFormat_HEVC,
            Codec::Vp8 => MFVideoFormat_VP80,
            Codec::Vp9 => MFVideoFormat_VP90,
            Codec::Av1 => MFVideoFormat_AV1,
        };
        let transform = find(&MFT_CATEGORY_VIDEO_DECODER, &codec)?;
        // SAFETY: calls on an object of this thread.
        unsafe {
            if let Ok(a) = transform.GetAttributes() {
                // Each picture at once, not once those that might go before it came.
                let _ = a.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            let input = video_type(&codec)?;
            // A guess, corrected by the stream itself.
            input.SetUINT64(&MF_MT_FRAME_SIZE, 1920 << 32 | 1080)?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_MixedInterlaceOrProgressive.0 as u32)?;
            transform.SetInputType(0, &input, 0)?;
        }
        choose_nv12(&transform)?;
        Ok(Self {
            transform,
            converter: None,
            newest: None,
        })
    }

    pub fn push(&mut self, frame: &[u8], seconds: f64) -> Result<()> {
        let sample = sample_of(frame.len() as u32, Some(frame))?;
        // SAFETY: calls on objects of this thread.
        unsafe {
            sample.SetSampleTime((seconds * PER_SECOND) as i64)?;
            match self.transform.ProcessInput(0, &sample, 0) {
                Err(e) if e.code() == MF_E_NOTACCEPTING => {
                    self.drain()?;
                    self.transform.ProcessInput(0, &sample, 0)?;
                }
                r => r?,
            }
        }
        self.drain()
    }

    fn drain(&mut self) -> Result<()> {
        loop {
            match output(&self.transform) {
                Ok(Some(s)) => self.newest = Some(s),
                Ok(None) => return Ok(()),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    // What came out before has the old size.
                    (self.converter, self.newest) = (None, None);
                    choose_nv12(&self.transform)?;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// The newest picture since the last call: older ones are never converted.
    pub fn take(&mut self) -> Result<Option<Picture>> {
        let Some(sample) = self.newest.take() else { return Ok(None) };
        if self.converter.is_none() {
            // SAFETY: a plain getter.
            self.converter = Some(Converter::new(&unsafe { self.transform.GetOutputCurrentType(0) }?)?);
        }
        self.converter.as_ref().map(|c| c.convert(&sample)).transpose()
    }
}

fn find(category: &GUID, input: &GUID) -> Result<IMFTransform> {
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: *input,
    };
    let flags = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER;
    let mut list = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: `take_list` frees what the call allocated.
    let found = unsafe {
        MFTEnumEx(*category, flags, Some(&input), None, &mut list, &mut count)?;
        take_list(list, count)
    };
    // SAFETY: a plain call.
    let mut made = found.iter().map(|a| unsafe { a.ActivateObject::<IMFTransform>() });
    made.find(Result::is_ok).unwrap_or(Err(MF_E_TOPO_CODEC_NOT_FOUND.into()))
}

/// # Safety
/// `list` holds `count` objects and was allocated by Media Foundation for the caller.
unsafe fn take_list(list: *mut Option<IMFActivate>, count: u32) -> Vec<IMFActivate> {
    if list.is_null() {
        return Vec::new();
    }
    // SAFETY: as the caller promises; each is taken once, then the array itself is freed.
    unsafe {
        let all = (0..count as usize).filter_map(|i| list.add(i).read()).collect();
        CoTaskMemFree(Some(list.cast()));
        all
    }
}

fn choose_nv12(t: &IMFTransform) -> Result<()> {
    // SAFETY: calls on an object of this thread; the list ends with an error.
    unsafe {
        for i in 0.. {
            let kind = t.GetOutputAvailableType(0, i)?;
            if kind.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                return t.SetOutputType(0, &kind, 0);
            }
        }
    }
    Ok(())
}

/// A decoder's pictures to BGRA, with the stream's own color matrix.
struct Converter {
    transform: IMFTransform,
    size: RECT,
}

impl Converter {
    fn new(from: &IMFMediaType) -> Result<Self> {
        let area = picture_area(from)?;
        let (w, h) = ((area.right - area.left) as u32, (area.bottom - area.top) as u32);
        // SAFETY: calls on objects of this thread.
        unsafe {
            let transform: IMFTransform = CoCreateInstance(&CLSID_VideoProcessorMFT, None, CLSCTX_INPROC_SERVER)?;
            transform.SetInputType(0, from, 0)?;
            let to = video_type(&MFVideoFormat_ARGB32)?;
            to.SetUINT64(&MF_MT_FRAME_SIZE, u64::from(w) << 32 | u64::from(h))?;
            to.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
            to.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            transform.SetOutputType(0, &to, 0)?;
            transform.cast::<IMFVideoProcessorControl>()?.SetSourceRectangle(Some(&area))?;
            let size = RECT {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            };
            Ok(Self { transform, size })
        }
    }

    fn convert(&self, sample: &IMFSample) -> Result<Picture> {
        // SAFETY: calls on objects of this thread.
        unsafe {
            self.transform.ProcessInput(0, sample, 0)?;
            let out = output(&self.transform)?.ok_or(Error::from(MF_E_TRANSFORM_NEED_MORE_INPUT))?;
            picture(&out.ConvertToContiguousBuffer()?, self.size, self.size.right * 4, self.size.bottom as usize)
        }
    }
}

/// Reads a source from its beginning, its frames decoded: a file, a piece of an HLS stream, a
/// capture device.
pub struct Reader {
    reader: IMFSourceReader,
    look: Option<Look>,
}

/// How a frame becomes a picture.
enum Look {
    /// It is one: where in the frame, its stride and lines.
    Ready(RECT, i32, usize),
    /// As it came from the decoder.
    Decoded(Converter),
}

pub enum Read {
    /// Seconds from the beginning.
    Frame(f64, IMFSample),
    Nothing,
    End,
}

impl Reader {
    /// `convert`: the reader makes the pictures itself.
    fn attributes(convert: bool) -> Result<IMFAttributes> {
        let mut a = None;
        // SAFETY: plain setters on a new object.
        unsafe {
            MFCreateAttributes(&mut a, 2)?;
            let a = a.ok_or(Error::from(E_NOTIMPL))?;
            if convert {
                a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            }
            a.SetUINT32(&MF_LOW_LATENCY, 1)?;
            Ok(a)
        }
    }

    pub fn open(data: Data, content_type: &str) -> Result<Self> {
        let stream: IStream = data.into();
        // SAFETY: calls on objects of this thread.
        unsafe {
            let bytes = MFCreateMFByteStreamOnStream(&stream)?;
            let kind: Vec<u16> = content_type.encode_utf16().chain([0]).collect();
            bytes
                .cast::<IMFAttributes>()?
                .SetString(&MF_BYTESTREAM_CONTENT_TYPE, windows::core::PCWSTR(kind.as_ptr()))?;
            // The frames as decoded, 8 or 10 bits a color. Reader-made pictures come at the rate the
            // file states, or Windows guesses (15 a second for WebM): the frames between are lost.
            let reader = MFCreateSourceReaderFromByteStream(&bytes, &Self::attributes(false)?)?;
            Self::set_up(reader, &[MFVideoFormat_NV12, MFVideoFormat_P010])
        }
    }

    /// As sharp as the device goes, up to 1080p.
    pub fn device(is_it: impl Fn(&str, &str) -> bool) -> Result<Self> {
        let named = |d: &IMFActivate| {
            (
                text(d, &LINK).unwrap_or_default(),
                text(d, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_default(),
            )
        };
        let found = device_list()?.into_iter().find(|d| {
            let (id, name) = named(d);
            is_it(&id, &name)
        });
        // SAFETY: calls on objects of this thread.
        unsafe {
            let source: IMFMediaSource = found.ok_or(Error::from(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED))?.ActivateObject()?;
            let reader = MFCreateSourceReaderFromMediaSource(&source, &Self::attributes(true)?)?;
            let types = (0..).map_while(|i| reader.GetNativeMediaType(VIDEO, i).ok());
            let best = types.max_by_key(|t| {
                let (w, h) = two(t, &MF_MT_FRAME_SIZE).unwrap_or_default();
                let (n, d) = two(t, &MF_MT_FRAME_RATE).unwrap_or((0, 1));
                (w <= 1920 && h <= 1080, u64::from(w) * u64::from(h), n / d.max(1))
            });
            if let Some(t) = best {
                reader.SetCurrentMediaType(VIDEO, None, &t)?;
            }
            Self::set_up(reader, &[MFVideoFormat_ARGB32])
        }
    }

    /// `kinds`: the first of them it can give.
    fn set_up(reader: IMFSourceReader, kinds: &[GUID]) -> Result<Self> {
        // SAFETY: calls on objects of this thread.
        unsafe {
            reader.SetStreamSelection(ALL, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            let mut chosen = Err(Error::from(MF_E_INVALIDMEDIATYPE));
            for k in kinds {
                chosen = reader.SetCurrentMediaType(VIDEO, None, &video_type(k)?);
                if chosen.is_ok() {
                    break;
                }
            }
            chosen?;
        }
        Ok(Self { reader, look: None })
    }

    /// Seconds; none for a device or a live piece.
    pub fn duration(&self) -> Option<f64> {
        // SAFETY: a plain getter.
        let v = unsafe { self.reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION) }.ok()?;
        u64::try_from(&v).ok().map(|d| d as f64 / PER_SECOND)
    }

    pub fn seek(&self, seconds: f64) -> Result<()> {
        let to = PROPVARIANT::from((seconds.max(0.0) * PER_SECOND) as i64);
        // SAFETY: a zero GUID means the 100 ns the value is in.
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &to) }
    }

    /// Waits for the next frame.
    pub fn read(&mut self) -> Result<Read> {
        let (mut flags, mut time, mut sample) = (0, 0, None);
        // SAFETY: the places written to live through the call.
        unsafe {
            self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
        }
        let has = |f: MF_SOURCE_READER_FLAG| flags & f.0 as u32 != 0;
        if has(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) {
            self.look = None;
        }
        Ok(match sample {
            Some(s) => Read::Frame(time as f64 / PER_SECOND, s),
            None if has(MF_SOURCE_READERF_ENDOFSTREAM) || has(MF_SOURCE_READERF_ERROR) => Read::End,
            None => Read::Nothing,
        })
    }

    pub fn picture(&mut self, sample: &IMFSample) -> Result<Picture> {
        let look = match &mut self.look {
            Some(l) => l,
            none => {
                // SAFETY: plain getters.
                let t = unsafe { self.reader.GetCurrentMediaType(VIDEO) }?;
                // SAFETY: a plain getter.
                let made = if unsafe { t.GetGUID(&MF_MT_SUBTYPE) }? == MFVideoFormat_ARGB32 {
                    let (w, h) = two(&t, &MF_MT_FRAME_SIZE).ok_or(Error::from(MF_E_INVALIDMEDIATYPE))?;
                    // SAFETY: a plain getter.
                    let stride = unsafe { t.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.map_or(w as i32 * 4, |s| s as i32);
                    Look::Ready(picture_area(&t)?, stride, h as usize)
                } else {
                    Look::Decoded(Converter::new(&t)?)
                };
                none.insert(made)
            }
        };
        match look {
            // SAFETY: a plain call.
            Look::Ready(area, stride, lines) => picture(&unsafe { sample.ConvertToContiguousBuffer() }?, *area, *stride, *lines),
            Look::Decoded(c) => c.convert(sample),
        }
    }
}

const LINK: GUID = MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK;

fn device_list() -> Result<Vec<IMFActivate>> {
    let mut a = None;
    let mut list = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: `take_list` frees what the call allocated.
    unsafe {
        MFCreateAttributes(&mut a, 1)?;
        let a = a.ok_or(Error::from(E_NOTIMPL))?;
        a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        MFEnumDeviceSources(&a, &mut list, &mut count)?;
        Ok(take_list(list, count))
    }
}

fn text(a: &IMFActivate, key: &GUID) -> Option<String> {
    let mut s = PWSTR::null();
    let mut len = 0;
    // SAFETY: the string is ours to free once it is copied.
    unsafe {
        a.GetAllocatedString(key, &mut s, &mut len).ok()?;
        let copy = s.to_string().ok();
        CoTaskMemFree(Some(s.0.cast()));
        copy
    }
}

/// The capture devices there are now, id and name. Opens none.
pub fn devices() -> Vec<(String, String)> {
    let Some(_media) = Media::start() else { return Vec::new() };
    let list = device_list().unwrap_or_default();
    let named = |d: &IMFActivate| Some((text(d, &LINK)?, text(d, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)?));
    list.iter().filter_map(named).collect()
}

/// Why a capture device can't be shown.
pub fn device_end(e: &Error) -> VideoEnd {
    // "In use by another program", and what a driver says when it is.
    const SHARING: HRESULT = HRESULT(0x8007_0020_u32 as _);
    let (reason, message) = match e.code() {
        E_ACCESSDENIED => (
            VideoEndReason::NotAllowed,
            tr!("MCS may not use the camera. Allow it in this computer's privacy settings, then try again."),
        ),
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED => (VideoEndReason::Lost, tr!("The device isn't connected.")),
        SHARING | MF_E_HW_MFT_FAILED_START_STREAMING => (VideoEndReason::Lost, tr!("The device can't be opened: another program may be using it.")),
        _ => return super::lost(e.message()),
    };
    VideoEnd {
        reason,
        message: message.into(),
    }
}

type ReadAt = Box<dyn FnMut(u64, &mut [u8]) -> io::Result<usize> + Send>;

/// Bytes for Media Foundation to read, from any place, on threads of its own.
#[implement(IStream)]
pub struct Data {
    size: u64,
    /// The place it reads at, and what reads.
    at: Mutex<(u64, ReadAt)>,
}

impl Data {
    pub fn new(size: u64, read_at: impl FnMut(u64, &mut [u8]) -> io::Result<usize> + Send + 'static) -> Self {
        Self {
            size,
            at: Mutex::new((0, Box::new(read_at))),
        }
    }

    pub fn memory(bytes: Vec<u8>) -> Self {
        Self::new(bytes.len() as u64, move |at, out| {
            let mut rest = bytes.get(at as usize..).unwrap_or_default();
            io::Read::read(&mut rest, out)
        })
    }
}

impl ISequentialStream_Impl for Data_Impl {
    fn Read(&self, to: *mut core::ffi::c_void, count: u32, read: *mut u32) -> HRESULT {
        let mut at = self.at.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (place, read_at) = &mut *at;
        let mut done = 0;
        if !to.is_null() {
            // SAFETY: the caller's buffer has room for `count` bytes; zeroed before it is a slice.
            let out = unsafe {
                std::ptr::write_bytes(to.cast::<u8>(), 0, count as usize);
                std::slice::from_raw_parts_mut(to.cast::<u8>(), count as usize)
            };
            // COM must not see a panic.
            let all = std::panic::AssertUnwindSafe(|| {
                while let Some(room) = out.get_mut(done..).filter(|r| !r.is_empty()) {
                    match read_at(*place, room) {
                        Ok(0) => break,
                        Ok(n) => (done, *place) = (done + n, *place + n as u64),
                        Err(_) => return false,
                    }
                }
                true
            });
            if !std::panic::catch_unwind(all).unwrap_or(false) {
                return HRESULT(0x8003_001E_u32 as _); // STG_E_READFAULT
            }
        }
        if !read.is_null() {
            // SAFETY: the caller's place for the count.
            unsafe { *read = done as u32 };
        }
        S_OK
    }

    fn Write(&self, _: *const core::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        E_NOTIMPL
    }
}

#[allow(non_snake_case)]
impl IStream_Impl for Data_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, new: *mut u64) -> Result<()> {
        let mut at = self.at.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let base = match from {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => at.0,
            STREAM_SEEK_END => self.size,
            _ => return Err(E_NOTIMPL.into()),
        };
        at.0 = base.checked_add_signed(by).ok_or(Error::from(E_NOTIMPL))?;
        if !new.is_null() {
            // SAFETY: the caller's place for the new position.
            unsafe { *new = at.0 };
        }
        Ok(())
    }

    fn Stat(&self, to: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if !to.is_null() {
            let s = STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: self.size,
                ..Default::default()
            };
            // SAFETY: the caller's place for it.
            unsafe { to.write(s) };
        }
        Ok(())
    }

    fn SetSize(&self, _: u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }
    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Clone(&self) -> Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}
