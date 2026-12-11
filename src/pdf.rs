//! PDF pages through PDFium, loaded at run time from the package's `lib/`
//! (or `SHELF_PDFIUM`), and rendered on a worker thread, since PDFium is
//! neither fast on the handheld nor safe to call from several threads.

use libloading::Library;
use std::ffi::{c_char, c_int, c_ulong, c_void, CString};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

type Ptr = *mut c_void;

#[repr(C)]
struct FileAccess {
    file_len: c_ulong,
    get_block: unsafe extern "C" fn(param: *mut c_void, position: c_ulong, buf: *mut u8, size: c_ulong) -> c_int,
    param: *mut c_void,
}

unsafe extern "C" fn read_pdf_block(param: *mut c_void, position: c_ulong, buf: *mut u8, size: c_ulong) -> c_int {
    if param.is_null() || buf.is_null() {
        return 0;
    }
    let file = &mut *(param as *mut File);
    if file.seek(SeekFrom::Start(position as u64)).is_err() {
        return 0;
    }
    let dst = std::slice::from_raw_parts_mut(buf, size as usize);
    let mut read_total = 0;
    while read_total < dst.len() {
        match file.read(&mut dst[read_total..]) {
            Ok(0) => break,
            Ok(n) => read_total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return 0,
        }
    }
    c_int::from(read_total == dst.len())
}

struct Api {
    _lib: Library,
    load_document: unsafe extern "C" fn(*const c_char, *const c_char) -> Ptr,
    load_custom_document: Option<unsafe extern "C" fn(*mut FileAccess, *const c_char) -> Ptr>,
    close_document: unsafe extern "C" fn(Ptr),
    last_error: unsafe extern "C" fn() -> c_ulong,
    page_count: unsafe extern "C" fn(Ptr) -> c_int,
    load_page: unsafe extern "C" fn(Ptr, c_int) -> Ptr,
    close_page: unsafe extern "C" fn(Ptr),
    page_width: unsafe extern "C" fn(Ptr) -> f32,
    page_height: unsafe extern "C" fn(Ptr) -> f32,
    bitmap_create: unsafe extern "C" fn(c_int, c_int, c_int) -> Ptr,
    bitmap_fill: unsafe extern "C" fn(Ptr, c_int, c_int, c_int, c_int, c_ulong) -> c_int,
    bitmap_buffer: unsafe extern "C" fn(Ptr) -> *mut u8,
    bitmap_stride: unsafe extern "C" fn(Ptr) -> c_int,
    bitmap_destroy: unsafe extern "C" fn(Ptr),
    render: unsafe extern "C" fn(Ptr, Ptr, c_int, c_int, c_int, c_int, c_int, c_int),
}

fn library_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else if cfg!(windows) {
        "pdfium.dll"
    } else {
        "libpdfium.so"
    }
}

/// Where PDFium may be: `SHELF_PDFIUM`, the package's `lib/` beside `bin/`,
/// and the development copy in `vendor/pdfium/lib`.
pub fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(path) = std::env::var_os("SHELF_PDFIUM") {
        out.push(PathBuf::from(path));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(bin) = exe.parent() {
            out.push(bin.join("../lib").join(library_name()));
            out.push(bin.join(library_name()));
        }
    }
    if let Some(dir) = std::env::var_os("GIZLET_APP_DIR") {
        out.push(PathBuf::from(dir).join("lib").join(library_name()));
    }
    out.push(PathBuf::from("vendor/pdfium/lib").join(library_name()));
    #[cfg(windows)]
    out.push(PathBuf::from("vendor/pdfium/bin").join(library_name()));
    out
}

impl Api {
    fn load() -> Result<Api, String> {
        let path =
            candidates().into_iter().find(|p| p.is_file()).ok_or_else(|| format!("{} not found", library_name()))?;
        let lib = unsafe { Library::new(&path) }.map_err(|e| e.to_string())?;
        unsafe fn find<T: Copy>(lib: &Library, name: &str) -> Result<T, String> {
            lib.get::<T>(name.as_bytes()).map(|s| *s).map_err(|_| format!("{name} missing"))
        }
        unsafe {
            let init: unsafe extern "C" fn() = find(&lib, "FPDF_InitLibrary")?;
            init();
            Ok(Api {
                load_document: find(&lib, "FPDF_LoadDocument")?,
                load_custom_document: find(&lib, "FPDF_LoadCustomDocument").ok(),
                close_document: find(&lib, "FPDF_CloseDocument")?,
                last_error: find(&lib, "FPDF_GetLastError")?,
                page_count: find(&lib, "FPDF_GetPageCount")?,
                load_page: find(&lib, "FPDF_LoadPage")?,
                close_page: find(&lib, "FPDF_ClosePage")?,
                page_width: find(&lib, "FPDF_GetPageWidthF")?,
                page_height: find(&lib, "FPDF_GetPageHeightF")?,
                bitmap_create: find(&lib, "FPDFBitmap_Create")?,
                bitmap_fill: find(&lib, "FPDFBitmap_FillRect")?,
                bitmap_buffer: find(&lib, "FPDFBitmap_GetBuffer")?,
                bitmap_stride: find(&lib, "FPDFBitmap_GetStride")?,
                bitmap_destroy: find(&lib, "FPDFBitmap_Destroy")?,
                render: find(&lib, "FPDF_RenderPageBitmap")?,
                _lib: lib,
            })
        }
    }
}

/// How a page is fitted into the requested box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The whole page inside the box.
    Page,
    /// The box's width, however tall that makes it.
    Width,
}

/// A rendered page: RGBA without row padding.
#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub path: PathBuf,
    /// From 1; 0 only opens the document to count its pages.
    pub page: u32,
    pub width: u32,
    pub height: u32,
    pub fit: Fit,
    /// Returned with the reply, to tell requests apart.
    pub tag: u64,
}

pub enum Reply {
    Pages { path: PathBuf, count: u32 },
    Page { request: Request, image: Image },
    Failed { request: Request, error: String },
}

/// The pixel size of a `w`×`h` point page fitted into `bw`×`bh`.
pub fn fitted(w: f32, h: f32, bw: u32, bh: u32, fit: Fit) -> (u32, u32) {
    let scale = match fit {
        Fit::Page => (bw as f32 / w).min(bh as f32 / h),
        Fit::Width => bw as f32 / w,
    };
    (((w * scale).round() as u32).clamp(1, 4096), ((h * scale).round() as u32).clamp(1, 8192))
}

struct OpenDoc {
    path: PathBuf,
    doc: Ptr,
    // Kept alive until after `FPDF_CloseDocument` when opened via `FPDF_LoadCustomDocument`.
    _access: Option<(Box<FileAccess>, Box<File>)>,
}

struct Worker {
    api: Api,
    doc: Option<OpenDoc>,
}

impl Worker {
    fn close(&mut self) {
        if let Some(open) = self.doc.take() {
            unsafe { (self.api.close_document)(open.doc) };
            drop(open._access);
        }
    }

    fn document(&mut self, path: &Path) -> Result<Ptr, String> {
        if let Some(open) = &self.doc {
            if open.path == path {
                return Ok(open.doc);
            }
        }
        self.close();
        if let Some(load_custom) = self.api.load_custom_document {
            let file = File::open(path).map_err(|e| e.to_string())?;
            let len = file.metadata().map_err(|e| e.to_string())?.len();
            if len <= c_ulong::MAX as u64 {
                let file_len = len as c_ulong;
                let mut boxed_file = Box::new(file);
                let mut access = Box::new(FileAccess {
                    file_len,
                    get_block: read_pdf_block,
                    param: (&mut *boxed_file as *mut File).cast(),
                });
                let doc = unsafe { load_custom(&mut *access, std::ptr::null()) };
                if doc.is_null() {
                    return Err(format!("PDFium error {}", unsafe { (self.api.last_error)() }));
                }
                self.doc = Some(OpenDoc { path: path.to_path_buf(), doc, _access: Some((access, boxed_file)) });
                return Ok(doc);
            }
        }
        let c = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        let doc = unsafe { (self.api.load_document)(c.as_ptr(), std::ptr::null()) };
        if doc.is_null() {
            return Err(format!("PDFium error {}", unsafe { (self.api.last_error)() }));
        }
        self.doc = Some(OpenDoc { path: path.to_path_buf(), doc, _access: None });
        Ok(doc)
    }

    fn handle(&mut self, request: Request) -> Reply {
        let result = (|| {
            let doc = self.document(&request.path)?;
            let count = unsafe { (self.api.page_count)(doc) }.max(0) as u32;
            if request.page == 0 {
                return Ok(Err(count));
            }
            if request.page > count {
                return Err(format!("page {} of {count}", request.page));
            }
            unsafe {
                let page = (self.api.load_page)(doc, request.page as c_int - 1);
                if page.is_null() {
                    return Err("cannot load the page".into());
                }
                let (w, h) = ((self.api.page_width)(page), (self.api.page_height)(page));
                let (pw, ph) = fitted(w.max(1.0), h.max(1.0), request.width.max(1), request.height.max(1), request.fit);
                let bitmap = (self.api.bitmap_create)(pw as c_int, ph as c_int, 0);
                if bitmap.is_null() {
                    (self.api.close_page)(page);
                    return Err("out of memory".into());
                }
                (self.api.bitmap_fill)(bitmap, 0, 0, pw as c_int, ph as c_int, 0xFFFF_FFFF);
                (self.api.render)(bitmap, page, 0, 0, pw as c_int, ph as c_int, 0, 0x01);
                let stride = (self.api.bitmap_stride)(bitmap) as usize;
                let buffer = (self.api.bitmap_buffer)(bitmap);
                let row_bytes = pw as usize * 4;
                let mut rgba = vec![0u8; ph as usize * row_bytes];
                for y in 0..ph as usize {
                    let src = std::slice::from_raw_parts(buffer.add(y * stride), row_bytes);
                    let dst = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                    for (s, d) in src.as_chunks::<4>().0.iter().zip(dst.as_chunks_mut::<4>().0.iter_mut()) {
                        d[0] = s[2];
                        d[1] = s[1];
                        d[2] = s[0];
                        d[3] = 255;
                    }
                }
                (self.api.bitmap_destroy)(bitmap);
                (self.api.close_page)(page);
                Ok(Ok(Image { width: pw, height: ph, rgba }))
            }
        })();
        match result {
            Ok(Ok(image)) => Reply::Page { request, image },
            Ok(Err(count)) => Reply::Pages { path: request.path, count },
            Err(error) => Reply::Failed { request, error },
        }
    }
}

/// Renders pages on its own thread. Requests are served newest first, and
/// older requests for the same purpose (`tag`) are dropped.
pub struct Renderer {
    requests: mpsc::Sender<Request>,
    replies: mpsc::Receiver<Reply>,
    pub error: Option<String>,
}

impl Renderer {
    pub fn start() -> Renderer {
        let (requests, queue) = mpsc::channel::<Request>();
        let (done, replies) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel::<Option<String>>();
        std::thread::spawn(move || {
            let api = match Api::load() {
                Ok(api) => {
                    let _ = ready_tx.send(None);
                    api
                }
                Err(e) => {
                    let _ = ready_tx.send(Some(e));
                    return;
                }
            };
            let mut worker = Worker { api, doc: None };
            let mut waiting: Vec<Request> = Vec::new();
            loop {
                if waiting.is_empty() {
                    match queue.recv() {
                        Ok(r) => waiting.push(r),
                        Err(_) => break,
                    }
                }
                waiting.extend(queue.try_iter());
                let request = waiting.pop().unwrap();
                waiting.retain(|r| r.tag != request.tag || r.page == 0);
                if done.send(worker.handle(request)).is_err() {
                    break;
                }
            }
            worker.close();
        });
        let error = ready_rx.recv().unwrap_or(Some("PDFium did not start".into()));
        Renderer { requests, replies, error }
    }

    pub fn request(&self, request: Request) {
        let _ = self.requests.send(request);
    }

    pub fn replies(&self) -> Vec<Reply> {
        self.replies.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_pages_into_the_screen() {
        assert_eq!(fitted(595.0, 842.0, 640, 480, Fit::Page), (339, 480));
        assert_eq!(fitted(595.0, 842.0, 640, 480, Fit::Width), (640, 906));
        assert_eq!(fitted(842.0, 595.0, 640, 480, Fit::Page), (640, 452));
    }
}
