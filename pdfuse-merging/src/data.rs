use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, SaveOptions};
use pdfuse_parameters::{
    path::{SafePath, SourcePath},
    Bookmarks, Parameters,
};
use pdfuse_utils::{
    collections::ensure_sorted, error_t, finish_busy_indicator, get_registered_busy_indicator,
    get_registered_progress_iterator, get_registered_progress_iterator_parallel, log::error,
    Indexed,
};
use rayon::iter::ParallelIterator;
use size_guide::SizeGuide;
use std::{collections::HashSet, env, error::Error, fmt::Display, fs::File, path::Path};

pub use imager::Imager;
pub use loaded_document::LoadedDocument;
pub use loaded_document::convert_document_to_pdf;
pub use loaded_image::LoadedImage;

use crate::{conditional_slow_down, data::loaded_image::LoadableImage, error::DocumentLoadError};
mod bookmarks;
mod document_source;
mod imager;
mod loaded_document;
mod loaded_image;
mod optional_thread;
mod size_guide;
use optional_thread::OptionalThread;

/// Applies `f` to each element of `iter` and collects the results into a `Vec`
fn vector_map<U, F, W>(iter: Vec<U>, f: F, message: &str) -> Vec<W>
where
    F: FnMut(U) -> W,
{
    if iter.is_empty() {
        return Default::default();
    }
    get_registered_progress_iterator(iter.into_iter(), message.to_owned())
        .map(f)
        .collect()
}

/// Blue, used for the per-file bookmarks PDFuse generates so they read as
/// distinct from bookmarks carried over from the input documents (black).
const FILE_BOOKMARK_COLOR: [f32; 3] = [0.0, 0.0, 1.0];

pub enum Data {
    LoadableImage(LoadableImage),
    Image(LoadedImage),
    Document(LoadedDocument),
}

pub type PdfResult<T> = std::result::Result<T, DocumentLoadError>;
pub type IndexedPdfResult<T> = Indexed<PdfResult<T>>;

impl From<LoadedImage> for Data {
    fn from(value: LoadedImage) -> Self {
        Self::Image(value)
    }
}

impl From<LoadedDocument> for Data {
    fn from(value: LoadedDocument) -> Self {
        Self::Document(value)
    }
}

impl Display for Data {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Data::Image(image_data) => write!(
                f,
                "Image data: {w}x{h}, from \"{path}\"",
                w = image_data.width(),
                h = image_data.height(),
                path = image_data.source_path().display()
            ),
            Data::Document(document_data) => document_data.fmt(f),
            Data::LoadableImage(loadable_image) => {
                write!(f, "Image file from {}", loadable_image.path())
            }
        }
    }
}

/// Named struct containing 3 vector of SourcePaths, divided by their type.
struct SplitPathsResult {
    images: Vec<Indexed<SafePath>>,
    pdfs: Vec<Indexed<SafePath>>,
    docs: Vec<Indexed<SafePath>>,
}
/// Splits given iterable of indexed `SourcePath`s into 3 vectors and puts them into a named struct.
///
/// # Panics
///
/// Panics if .
///
/// # Errors
///
/// This function will return an error if .
fn split_paths(sources: Vec<Indexed<SourcePath>>) -> SplitPathsResult {
    let mut images_to_load: Vec<Indexed<SafePath>> = Vec::with_capacity(sources.len());
    let mut pdfs_to_load: Vec<Indexed<SafePath>> = Vec::with_capacity(sources.len());
    let mut documents_to_pdf: Vec<Indexed<SafePath>> = Vec::with_capacity(sources.len());
    for isp in sources {
        let index = isp.index();
        match isp.take_out() {
            SourcePath::Image(spath) => images_to_load.push((index, spath).into()),
            SourcePath::Pdf(spath) => pdfs_to_load.push((index, spath).into()),
            SourcePath::LibreDocument(spath) => documents_to_pdf.push((index, spath).into()),
        }
    }
    SplitPathsResult {
        images: images_to_load,
        pdfs: pdfs_to_load,
        docs: documents_to_pdf,
    }
}

/// Like <code>run_in_parallel_with_libre</code> but when there are no documents or if the fallback size is forced.
fn size_information_not_needed(
    loaded_images: Vec<IndexedPdfResult<Data>>,
    loaded_pdfs: Vec<IndexedPdfResult<Data>>,
    parameters: &Parameters,
    optional_thread: OptionalThread,
) -> Vec<IndexedPdfResult<LoadedDocument>> {
    run_in_parallel_with_libre(loaded_images, loaded_pdfs, parameters, optional_thread)
}
/// Images (if any) do not need to rely on libre documents' sizes.
///
/// It's possible to start image conversion while the libre thread is running
fn run_in_parallel_with_libre(
    loaded_images: Vec<IndexedPdfResult<Data>>,
    loaded_pdfs: Vec<IndexedPdfResult<Data>>,
    parameters: &Parameters,
    optional_thread: OptionalThread,
) -> Vec<IndexedPdfResult<LoadedDocument>> {
    let mut loaded_images_pdfs: Vec<IndexedPdfResult<Data>> =
        loaded_images.into_iter().chain(loaded_pdfs).collect();

    let guide = SizeGuide::new(&mut loaded_images_pdfs, parameters);

    let images_and_pdfs = documentize(parameters, &guide, loaded_images_pdfs, "_&IMG PDF");

    // join the parallel thread now, after converting all images
    let converted_documents = optional_thread.get_converted_data();
    let loaded_documents = documentize(parameters, &guide, converted_documents, "_&IMG PDF DOC");

    images_and_pdfs
        .into_iter()
        .chain(loaded_documents)
        .collect()
}

/// Images need to rely on libre documents' sizes.
///
/// Image conversion has to wait until libre conversion finishes.
fn wait_for_libre(
    loaded_images: Vec<IndexedPdfResult<Data>>,
    loaded_pdfs: Vec<IndexedPdfResult<Data>>,
    parameters: &Parameters,
    optional_thread: OptionalThread,
) -> Vec<IndexedPdfResult<LoadedDocument>> {
    let loaded_converted_documents: Vec<IndexedPdfResult<Data>> =
        optional_thread.get_converted_data();

    let mut loaded_all: Vec<IndexedPdfResult<Data>> = loaded_pdfs
        .into_iter()
        .chain(loaded_images)
        .chain(loaded_converted_documents)
        .collect();

    let guide = SizeGuide::new(&mut loaded_all, parameters);

    documentize(parameters, &guide, loaded_all, "_& IMG PDF DOC")
}

fn sequential_documentize(
    parameters: &Parameters,
    guide: &SizeGuide,
    mut loaded_all: Vec<IndexedPdfResult<Data>>,
    message: &str,
) -> Vec<Indexed<Result<LoadedDocument, DocumentLoadError>>> {
    ensure_sorted(&mut loaded_all);
    assert!(loaded_all.is_sorted_by(|x, z| x.index() < z.index()));
    let iterator =
        get_registered_progress_iterator(loaded_all.into_iter(), message.to_owned() + " _SEQ");
    let mut imager: Option<Imager> = None;
    let mut output: Vec<Indexed<Result<LoadedDocument, DocumentLoadError>>> = vec![];
    let mut index = 0;
    for a in iterator {
        index = a.index();
        let _ = match a.take_out() {
            Err(e) => Err(e),
            Ok(item) => {
                match item {
                    Data::Document(loaded_document) => {
                        if let Some(img) = imager {
                            let new_images = img.close_and_into_loaded_document();
                            output.push(Indexed::new(index - 1, Ok(new_images)));
                            imager = None;
                        };
                        // let s = loaded_document.first_page_size();
                        // let s2 = loaded_document.last_page_size();
                        output.push(Indexed::new(index, Ok(loaded_document)));
                    }
                    Data::Image(loaded_image) => {
                        let refimg = imager.get_or_insert_with(|| {
                            Imager::new(
                                "title",
                                guide.get_size(index),
                                parameters.image_dpi,
                                parameters.margin,
                                parameters.image_quality,
                                parameters.image_lossless_compression,
                            )
                        });
                        match refimg.add_image(loaded_image) {
                            Ok(_) => (),
                            Err(e) => {
                                output.push(Indexed::new(index, Err(e.into())));
                                imager = None;
                            }
                        };
                    }
                    Data::LoadableImage(loadable_image) => {
                        let loaded_image_res = loadable_image.load();
                        if let Ok(loaded_image) = loaded_image_res {
                            let refimg = imager.get_or_insert_with(|| {
                                Imager::new(
                                    "title",
                                    guide.get_size(index),
                                    parameters.image_dpi,
                                    parameters.margin,
                                    parameters.image_quality,
                                    parameters.image_lossless_compression,
                                )
                            });
                            match refimg.add_image(loaded_image) {
                                Ok(_) => (),
                                Err(e) => {
                                    output.push(Indexed::new(index, Err(e.into())));
                                    imager = None;
                                }
                            };
                        }
                    }
                };
                Ok(())
            }
        };
    }
    if let Some(img) = imager {
        let new_images = img.close_and_into_loaded_document();
        output.push(Indexed::new(index, Ok(new_images)));
    }
    output
}

fn parallel_documentize(
    parameters: &Parameters,
    guide: &SizeGuide,
    loaded_all: Vec<IndexedPdfResult<Data>>,
    message: &str,
) -> Vec<Indexed<Result<LoadedDocument, DocumentLoadError>>> {
    let iterator =
        get_registered_progress_iterator_parallel(loaded_all, message.to_owned() + " PAR");
    iterator
        .map(|loaded| {
            conditional_slow_down();
            let index = loaded.index();
            let value = match loaded.take_out() {
                Err(e) => Err(e),
                Ok(item) => match item {
                    Data::Document(loaded_document) => Ok(loaded_document),
                    Data::Image(loaded_image) => {
                        one_image_imager(loaded_image, parameters, guide, index)
                    }
                    Data::LoadableImage(loadable_image) => match loadable_image.load() {
                        Ok(loaded_image) => {
                            one_image_imager(loaded_image, parameters, guide, index)
                        }
                        Err(e) => Err(DocumentLoadError::InvalidImage(e)),
                    },
                },
            };
            Indexed::new(index, value)
        })
        .collect()
}

fn parallel_documentize_seq(
    parameters: &Parameters,
    guide: &SizeGuide,
    loaded_all: Vec<IndexedPdfResult<Data>>,
    message: &str,
) -> Vec<Indexed<Result<LoadedDocument, DocumentLoadError>>> {
    let iterator =
        get_registered_progress_iterator(loaded_all.into_iter(), message.to_owned() + " PAR");
    iterator
        .map(|loaded| {
            conditional_slow_down();
            let index = loaded.index();
            let value = match loaded.take_out() {
                Err(e) => Err(e),
                Ok(item) => match item {
                    Data::Document(loaded_document) => Ok(loaded_document),
                    Data::Image(loaded_image) => {
                        one_image_imager(loaded_image, parameters, guide, index)
                    }
                    Data::LoadableImage(loadable_image) => match loadable_image.load() {
                        Ok(loaded_image) => {
                            one_image_imager(loaded_image, parameters, guide, index)
                        }
                        Err(e) => Err(DocumentLoadError::InvalidImage(e)),
                    },
                },
            };
            Indexed::new(index, value)
        })
        .collect()
}

fn documentize(
    parameters: &Parameters,
    guide: &SizeGuide,
    loaded_all: Vec<IndexedPdfResult<Data>>,
    message: &str,
) -> Vec<Indexed<Result<LoadedDocument, DocumentLoadError>>> {
    if let Ok(val) = env::var("PARALLEL") {
        if val == "SEQ" {
            parallel_documentize_seq(parameters, guide, loaded_all, message)
        } else {
            parallel_documentize(parameters, guide, loaded_all, message)
        }
    } else {
        sequential_documentize(parameters, guide, loaded_all, message)
    }
}

fn one_image_imager(
    image: LoadedImage,
    parameters: &Parameters,
    guide: &SizeGuide,
    index: usize,
) -> Result<LoadedDocument, DocumentLoadError> {
    let mut refimg = Imager::new(
        "title",
        guide.get_size(index),
        parameters.image_dpi,
        parameters.margin,
        parameters.image_quality,
        parameters.image_lossless_compression,
    );
    match refimg.add_image(image) {
        Ok(_) => Ok(refimg.close_and_into_loaded_document()),
        Err(e) => Err(e.into()),
    }
}

pub fn merge(sources: Vec<Indexed<SourcePath>>, parameters: &Parameters) {
    if !sources.is_sorted_by_key(|x| x.index()) {
        panic!("Paths are supposed to be sorted already!");
    }
    // let busy = BusyIndicator::new_with_message("Loading files...");
    let branch = SizeGuide::need_to_wait_for_pdf_threads(&sources, parameters);
    let SplitPathsResult {
        images: images_to_load,
        pdfs: pdfs_to_load,
        docs: documents_to_pdf,
    } = split_paths(sources);

    // Directly-specified document files reach here even without LibreOffice
    // (directory scans already drop them when it is unavailable). We cannot
    // convert them, so stop with an explicit error instead of silently
    // producing nothing.
    if !documents_to_pdf.is_empty() && parameters.libreoffice_path.is_none() {
        error_t!("error.libreoffice_not_found");
        return;
    }

    let conversion_thread = OptionalThread::create(documents_to_pdf, parameters);
    // load all PDFs as Data - limited only by disk IO
    let loaded_pdfs = vector_map(pdfs_to_load, preload_pdf_indexed, "_&Preloading PDFs");

    println!("{:?}",env::vars());
    let loaded_images: Vec<IndexedPdfResult<Data>> = if env::var("loadable") == Ok("1".into()) {
        vector_map(
            images_to_load,
            prenothing_image_indexed,
            "_&Prenothing images",
        )
    } else {
        vector_map(images_to_load, preload_image_indexed, "_&Preloading images")
    };
    // drop(busy);
    let mut all_documents_to_merge = match branch {
        size_guide::GuideRequirement::SizeInformationNotNeeded => {
            size_information_not_needed(loaded_images, loaded_pdfs, parameters, conversion_thread)
        }
        size_guide::GuideRequirement::WaitForLibreConversion => {
            wait_for_libre(loaded_images, loaded_pdfs, parameters, conversion_thread)
        }
        size_guide::GuideRequirement::RunInParallelWithLibreConversion => {
            run_in_parallel_with_libre(loaded_images, loaded_pdfs, parameters, conversion_thread)
        }
    };
    all_documents_to_merge.sort_unstable();
    if all_documents_to_merge.is_empty() {
        error_t!("error.no_valid_files");
        return;
    }
    merge_documents(
        all_documents_to_merge,
        &parameters.output_file,
        parameters.bookmarks,
    );
}

fn inspect_err(error: &impl Error) {
    error!("{error}")
}

fn preload_image_indexed(path: Indexed<SafePath>) -> Indexed<PdfResult<Data>> {
    path.map_with_index(|path| {
        LoadedImage::load(&path)
            .map(Into::into)
            .map_err(Into::into)
            .inspect_err(inspect_err)
    })
}
fn prenothing_image_indexed(path: Indexed<SafePath>) -> Indexed<PdfResult<Data>> {
    Indexed::new(
        path.index(),
        Ok(Data::LoadableImage(LoadableImage::new(path.take_out()))),
    )
}
fn preload_pdf_indexed(path: Indexed<SafePath>) -> Indexed<PdfResult<Data>> {
    path.map_with_index(preload_pdf)
}
fn preload_pdf(path: SafePath) -> PdfResult<Data> {
    conditional_slow_down();
    LoadedDocument::load_pdf(&path)
        .map(LoadedDocument::into)
        .inspect_err(inspect_err)
}

const INHERITABLE_PAGE_KEYS: [&[u8]; 4] = [b"MediaBox", b"CropBox", b"Resources", b"Rotate"];

// Pages can inherit these from ancestor Pages nodes; copy them onto the page
// because the source Pages nodes are dropped during the merge.
fn inherit_page_attributes(document: &mut Document, page_ids: &[ObjectId]) {
    for &page_id in page_ids {
        let Ok(page) = document.get_dictionary(page_id) else {
            continue;
        };
        let mut page = page.clone();
        let mut visited = HashSet::from([page_id]);
        let mut ancestor = page.get(b"Parent").and_then(Object::as_reference).ok();
        // Malformed files can have a cyclic Parent chain.
        while let Some(node_id) = ancestor.filter(|&id| visited.insert(id)) {
            let Ok(node) = document.get_dictionary(node_id) else {
                break;
            };
            for key in INHERITABLE_PAGE_KEYS {
                // The page's own or a nearer ancestor's value wins. Null means absent in PDF.
                if matches!(page.get(key), Err(_) | Ok(Object::Null)) {
                    if let Ok(value) = node.get(key) {
                        page.set(key, value.clone());
                    }
                }
            }
            ancestor = node.get(b"Parent").and_then(Object::as_reference).ok();
        }
        document.set_object(page_id, page);
    }
}

/// Titles the pages of one input and carries its own bookmarks over.
fn add_bookmarks(
    output: &mut Document,
    input: &Document,
    titles: &[String],
    page_ids: &[ObjectId],
    is_multi: bool,
) {
    // Without pages there is nothing for a bookmark to point at.
    let Some(&fallback_page) = page_ids.first() else {
        return;
    };
    if is_multi {
        // Image bundle: one source (hence one title) per page.
        for (title, page_id) in titles.iter().zip(page_ids.iter()) {
            output.add_bookmark(
                lopdf::Bookmark::new(title.clone(), FILE_BOOKMARK_COLOR, 0, *page_id),
                None,
            );
        }
    } else {
        // Single source (PDF or lone image): an optional per-file bookmark
        // at the first page, with the input document's own bookmarks
        // preserved beneath it (or at the top level when none is created).
        let file_parent = titles.first().map(|title| {
            output.add_bookmark(
                lopdf::Bookmark::new(title.clone(), FILE_BOOKMARK_COLOR, 0, fallback_page),
                None,
            )
        });
        // The input's outline objects are pruned later; carry its entries over.
        let entries = bookmarks::extract_bookmarks(input, fallback_page);
        bookmarks::add_to_document(output, &entries, file_parent);
    }
}

/// Moves one input's objects into `output` and returns its page ids in page order.
fn append_document(
    output: &mut Document,
    loaded_document: LoadedDocument,
    titles: &[String],
    catalog: &mut Option<Dictionary>,
) -> Vec<ObjectId> {
    let is_multi = loaded_document.source_paths().is_multi();
    let mut input: Document = loaded_document.into();
    // Every input numbers its objects from 1; shift them to avoid collisions.
    input.renumber_objects_with(output.max_id + 1);

    // Taken after renumbering, so the ids are valid in the output.
    let page_ids: Vec<ObjectId> = input.page_iter().collect();
    // Must run while the source page tree still exists.
    inherit_page_attributes(&mut input, &page_ids);
    add_bookmarks(output, &input, titles, &page_ids, is_multi);

    // Keep the first catalog for its document-level settings.
    *catalog = catalog.take().or_else(|| input.catalog().ok().cloned());
    // Inserting into `objects` directly does not advance `max_id`.
    output.max_id = input.max_id;
    output.objects.extend(input.objects);
    page_ids
}

/// Places all pages under a new page tree root, then removes objects that are no longer used.
fn build_page_tree(output: &mut Document, page_ids: &[ObjectId], mut catalog: Dictionary) {
    // A fresh Pages node, so that no input's inheritable attributes apply to other inputs.
    // Its id is reserved (created) first, to allow pages to refer to it.
    let pages_id = output.new_object_id();
    for &page_id in page_ids {
        if let Ok(page) = output.get_dictionary_mut(page_id) {
            page.set("Parent", pages_id);
        }
    }
    output.set_object(
        pages_id,
        dictionary! {
            "Type" => "Pages",
            "Count" => page_ids.len() as u32,
            "Kids" => page_ids.iter().copied().map(Object::Reference).collect::<Vec<_>>(),
        },
    );
    catalog.set("Pages", pages_id);
    // Points to one input's outline; `build_outline` adds the merged one.
    catalog.remove(b"Outlines");
    let catalog_id = output.add_object(catalog);
    output.trailer.set("Root", catalog_id);

    // Drops the inputs' old Catalog, Pages and Outline objects.
    output.prune_objects();
}

fn build_outlines(output: &mut Document) {
    // Close the id gaps left by pruning; also updates bookmark targets.
    output.renumber_objects();

    if let Some(outlines_id) = output.build_outline() {
        output
            .catalog_mut()
            .expect("Root is set above")
            .set("Outlines", Object::Reference(outlines_id));
    }
}

fn save_document(output: &mut Document, output_path: &Path) {
    // Object and xref streams give a smaller file; they require PDF 1.5.
    let options = SaveOptions {
        use_object_streams: true,
        use_xref_streams: true,
        ..Default::default()
    };
    output.compress();
    let mut file = File::create(output_path).expect("Destination should be writable");
    output
        .save_with_options(&mut file, options)
        .expect("Merged PDF should be written");
}

fn report_failed(errors: &[usize]) {
    if !errors.is_empty() {
        let indices = errors
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<String>>()
            .join(", ");
        error_t!(
            "error.failed_count",
            count = errors.len(),
            indices = indices
        );
    }
}

pub fn merge_documents(
    documents: Vec<IndexedPdfResult<LoadedDocument>>,
    output_path: &Path,
    bookmark: Bookmarks,
) {
    assert!(!documents.is_empty(), "No documents to merge!");
    let busy = get_registered_busy_indicator("_&Generating PDF...");
    assert!(
        documents.is_sorted_by_key(|i| i.index()),
        "Indices are out-of-order in merge_documents!"
    );
    let mut output_document = Document::with_version("1.5");
    let mut page_ids: Vec<ObjectId> = vec![];
    let mut catalog: Option<Dictionary> = None;
    let mut errors: Vec<usize> = vec![];
    // Running total, so per-file indices continue across sources.
    let mut bookmark_count = 0;
    for result in documents {
        if result.value().is_err() {
            errors.push(result.index());
            continue;
        }
        let (_index, res_loaded_document) = result.deconstruct();
        let loaded_document = res_loaded_document.expect("Already checked for errors");
        let titles = loaded_document
            .source_paths()
            .get_source_bookmarks(bookmark, bookmark_count);
        bookmark_count += titles.len();
        page_ids.extend(append_document(
            &mut output_document,
            loaded_document,
            &titles,
            &mut catalog,
        ));
    }

    if page_ids.is_empty() {
        error_t!("debug.root_not_found", item = "Page");
        finish_busy_indicator(&busy);
        return;
    }
    let Some(catalog) = catalog else {
        error_t!("debug.root_not_found", item = "Catalog");
        finish_busy_indicator(&busy);
        return;
    };

    build_page_tree(&mut output_document, &page_ids, catalog);
    build_outlines(&mut output_document);
    save_document(&mut output_document, output_path);
    report_failed(&errors);
    finish_busy_indicator(&busy);
}
