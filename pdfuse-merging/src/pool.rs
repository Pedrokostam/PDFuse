use rayon::prelude::*;
use std::{
    collections::VecDeque,
    io,
    num::NonZero,
    sync::{Condvar, Mutex},
};

use lopdf::Document;
use pdfuse_parameters::{
    path::{SafePath, SourcePath},
    Parameters, ParametersWithPaths,
};
use pdfuse_sizing::paper::CustomPage;
use pdfuse_utils::Indexed;

use crate::{
    data::{convert_document_to_pdf, Data, LoadedDocument},
    error::{DocumentLoadError, LibreConversionError},
};

#[derive(Debug)]
pub struct SizeInfo {
    pub value: Mutex<Option<CustomPage>>,
    pub semaphore: Condvar,
}
impl SizeInfo {
    pub fn wait(&self) -> CustomPage {
        let guard = self.value.lock().expect("I don't know how it can fail");
        let guard = self
            .semaphore
            .wait_while(guard, |v| v.is_none())
            .expect("It must eventually be Some");
        *guard
            .as_ref()
            .expect("The size must not be None at this point")
    }
    pub fn new_known(page: CustomPage) -> Self {
        SizeInfo {
            value: Mutex::new(Some(page)),
            semaphore: Condvar::new(),
        }
    }
    pub fn new() -> Self {
        SizeInfo {
            value: Mutex::new(None),
            semaphore: Condvar::new(),
        }
    }

    pub fn get(&self) -> Option<CustomPage> {
        let guard = self.value.lock().unwrap();
        *guard
    }
    pub fn is_set(&self) -> bool {
        let guard = self.value.lock().unwrap();
        guard.is_some()
    }
    pub fn set(&self, page: CustomPage) {
        let mut guard = self.value.lock().unwrap();
        *guard = Some(page);
        self.semaphore.notify_all();
    }
}

unsafe impl Send for SizeInfo {}
unsafe impl Sync for SizeInfo {}

enum SizeOption {
    NotNeeded,
    NeededBack(SizeInfo),
    NeededFront(SizeInfo),
}

pub type PdfResult<T> = std::result::Result<T, DocumentLoadError>;
pub type IndexedPdfResult<T> = Indexed<PdfResult<T>>;
fn create_document() -> Document {
    todo!()
}

fn get_pdf(path: &SafePath) -> Result<LoadedDocument, DocumentLoadError> {
    LoadedDocument::load_pdf(path)
}
fn get_libre(
    path: &SafePath,
    libre_path: Result<SafePath, LibreConversionError>,
    output_dir: Result<SafePath, LibreConversionError>,
) -> Result<LoadedDocument, DocumentLoadError> {
    todo!();
    //    let libre_path_sure = libre_path!;
    //    let output_dir_sure = output_dir!;
    // convert_document_to_pdf(path, &libre_path_sure, &output_dir_sure)!;
}
#[derive(Clone, Debug)]
struct ExtremePage {
    pub first: CustomPage,
    pub last: CustomPage,
}
#[derive(Clone, Debug)]
struct SizeStatus {
    pub needed: bool,
    pub page_sizes: Option<ExtremePage>,
}
#[allow(dead_code, unused_variables, unused_mut)]
fn process_spawn(
    source: Indexed<SourcePath>,
    libre_package: &Option<LibrePackage>,
    size_infos: &[SizeInfo],
    mut size_stati: &mut Mutex<Vec<SizeStatus>>,
    first_sized_item: usize,
) -> Indexed<Result<LoadedDocument, DocumentLoadError>> {
    let res = match source.value() {
        SourcePath::Image(safe_path) => todo!(),
        SourcePath::Pdf(safe_path) => get_pdf(safe_path),
        SourcePath::LibreDocument(safe_path) => todo!(),
    };
    let index = source.index();
    let mut size_stati = size_stati.get_mut().unwrap();
    let page_sizes: Option<ExtremePage> = match &res {
        Ok(doc) => {
            let first = doc.first_page_size().expect("Loaded docuements are valid");
            let last = doc.last_page_size().expect("Loaded docuements are valid");
            Some(ExtremePage { first, last })
        }
        Err(_) => {
            // this doc's errored - try to get the previous items' last page
            // or the next items first page
            if let Some(prev) = size_stati.get(index - 1).and_then(|x| x.page_sizes.clone()) {
                Some(prev)
            } else if let Some(next) = size_stati.get(index + 1).and_then(|x| x.page_sizes.clone())
            {
                Some(next)
            } else {
                // if no neighbours have size - make it accept one in the future
                let x = size_stati.get_mut(index).unwrap();
                x.needed = true;
                None
            }
        }
    };

    if let Some(extrema) = page_sizes {
        size_infos
            .iter()
            .zip(size_stati.iter())
            .skip(index + 1)
            .take_while(|(_, needs_size)| needs_size.needed)
            .for_each(|(size_info, _)| size_info.set(extrema.last));
        // Start from the next element, and set its  page size until getting to another
        // element with known size
        if first_sized_item == index {
            size_infos
                .iter()
                .zip(size_stati.iter())
                .take(index)
                .rev()
                .for_each(|(size_info, _)| size_info.set(extrema.first));
        }
    }
    if let Ok(doc) = &res {
        let last_page_size = doc
            .last_page_size()
            .expect("Converted documents should be valid");
    } else {
        if let Some(prev) = size_infos.get(index - 1).and_then(|x| x.get()) {
            size_infos[index].set(prev);
        }
    }
    Indexed::new(index, res)
}

/// Creates a directory in %TEMP% and returns its path.
///
/// # Panics
///
/// Panics if it can't create the directory.
pub fn create_temp_dir() -> Result<SafePath, LibreConversionError> {
    let temp_dir: SafePath = std::env::temp_dir().join("pdfuse").into();
    std::fs::create_dir_all(&temp_dir)
        .map_err(LibreConversionError::from)
        .map(|_| temp_dir)
}

struct LibrePackage {
    pub temp_dir: Result<SafePath, LibreConversionError>,
    pub libre_path: Result<SafePath, LibreConversionError>,
}
fn src_val(s1: &Indexed<SourcePath>) -> usize {
    match s1.value() {
        SourcePath::Image(_) => 10000 + s1.index(),
        SourcePath::Pdf(_) => 100 + s1.index(),
        SourcePath::LibreDocument(_) => s1.index(),
    }
}

#[allow(dead_code, unused_variables, unused_mut)]
pub fn coordinate(mut items: Vec<Indexed<SourcePath>>, parameters: &Parameters) {
    let document = create_document();
    let libre_package = if items.iter().any(|x| x.is_libre()) {
        Some(LibrePackage {
            temp_dir: create_temp_dir(),
            libre_path: match parameters.libreoffice_path.clone() {
                Some(p) => Ok(p),
                None => Err(LibreConversionError::LibreMissing),
            },
        })
    } else {
        None
    };

    items.sort_by(|x, y| src_val(x).cmp(&src_val(y)));
    // let mut item_queue: VecDeque<Indexed<SourcePath>> = items.into();

    let max_threads = std::thread::available_parallelism()
        .unwrap_or_else(|_| NonZero::<usize>::new(1).unwrap())
        .get();
    let mut libres: Vec<Indexed<SourcePath>> = vec![];
    let mut images: Vec<Indexed<SourcePath>> = vec![];
    let mut pdfs: Vec<Indexed<SourcePath>> = vec![];
    let mut thresholds: Vec<Indexed<SourcePath>> = vec![];
    let bag: Mutex<VecDeque<Indexed<Result<LoadedDocument, DocumentLoadError>>>> =
        Mutex::new(VecDeque::with_capacity(items.len()));
    let bag_semaphore = Condvar::new();
    let mut size_infos = Vec::with_capacity(items.len());
    let mut size_stati_1 = Vec::with_capacity(items.len());
    for i in 0..items.len() {
        size_infos.push(SizeInfo::new());
        size_stati_1.push(SizeStatus {
            needed: !items[i].is_sized(),
            page_sizes: None,
        });
    }
    let mut size_stati = Mutex::new(size_stati_1);
    let first_sized_item = items
        .iter()
        .position(|x| x.is_sized())
        .unwrap_or(items.len());

    std::thread::scope(|scope| {
        let merger = scope.spawn(move || {
            let next_index: Option<usize> = Some(0);
            while let Some(pending_index) = next_index {
                let bag_guard = bag.lock().unwrap();
                let bag_guard = &mut bag_semaphore
                    .wait_while(bag_guard, |x| x.is_empty())
                    .unwrap();
                if let Some(item) = bag_guard.pop_front_if(|x| x.index() == pending_index) {
                    todo!();
                }
            }
            document
        });

        items.into_par_iter().for_each(|item| {
            let res = process_spawn(
                item,
                &libre_package,
                &size_infos,
                &mut size_stati,
                first_sized_item,
            );
            let bag_guard = bag.lock().unwrap();
            let insertion_point = bag_guard.iter().position(|x| x.index() > res.index());
            match insertion_point {
                Some(i) => bag_guard.insert(i, res),
                None => bag_guard.push_back(res),
            };
            bag_semaphore.notify_one();
        });
        let merged_document = merger.join().expect("Merger thread failed");
    });

    // let first_sized_elem = items.iter().position(|x| x.is_sized());
    // for i in 0..items.len() {
    //     let prev = if i == 0 { None } else { Some(&items[i - 1]) };
    //     let curr = &items[i];
    //     let next = items.get(i + 1);
    //     let prev_sized = prev.map_or(true, |x| x.is_sized());
    //     let next_sized = next.map_or(true, |x| x.is_sized());
    //     let curr_sized = curr.is_sized();
    //     if curr_sized && !prev_sized && !next_sized {}
    // }
}
