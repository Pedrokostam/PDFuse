use pdfuse_parameters::path::SourcePath;
use pdfuse_parameters::Parameters;
use pdfuse_sizing::paper::CustomPage;
use pdfuse_sizing::Size;
use pdfuse_utils::Indexed;

use super::{Data, PdfResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum GuideRequirement {
    /// Two cases:
    /// <ul>
    ///     <li>There are only images and/or PDFs.</li>
    ///     <li>Fallback size is forced.</li>
    /// </ul>
    /// PDFs are ignored, since it easy to get their size.
    SizeInformationNotNeeded,
    /// There are libre documents <b>before</b> images and fallback size is not forced.
    WaitForLibreConversion,
    /// There are libre docuements, but their size will not affect images. Two cases:
    /// <ul>
    ///     <li>No libre documents are before images.</li>
    ///     <li>Fallback size is forced.</li>
    /// </ul>
    RunInParallelWithLibreConversion,
}
#[derive(Clone, Debug)]
pub(crate) struct SizeGuide {
    map: Vec<CustomPage>,
    fallback: CustomPage,
}
impl SizeGuide {
    pub fn need_to_wait_for_pdf_threads(
        source_paths: &[Indexed<SourcePath>],
        parameters: &Parameters,
    ) -> GuideRequirement {
        if parameters.force_image_page_fallback_size {
            return GuideRequirement::SizeInformationNotNeeded;
        }
        let mut document_before_image = false;
        let mut has_any_image = false;
        let mut has_any_document = false;
        let mut is_previous_element_document = false;
        let mut seen_sized = false;
        let mut has_leading_image = false;
        let mut leading_needs_libre = false;
        for path in source_paths.iter().map(|p| p.value()) {
            match path {
                SourcePath::Image(_) => {
                    has_any_image = true;
                    has_leading_image |= !seen_sized;
                    document_before_image |= is_previous_element_document;
                    is_previous_element_document = false;
                }
                SourcePath::Pdf(_) => {
                    // skip
                    seen_sized = true;
                    is_previous_element_document = false;
                }
                SourcePath::LibreDocument(_) => {
                    // Leading images inherit the size of the first sized element.
                    leading_needs_libre |= has_leading_image && !seen_sized;
                    seen_sized = true;
                    is_previous_element_document = true;
                    has_any_document = true;
                }
            }
        }
        let document_before_image = document_before_image || leading_needs_libre;
        match (has_any_image, has_any_document, document_before_image) {
            // No images, no worry
            (false, _, _) => GuideRequirement::SizeInformationNotNeeded,
            // No documents, no worry
            (true, false, _) => GuideRequirement::SizeInformationNotNeeded,
            // Docs before images
            (true, true, true) => GuideRequirement::WaitForLibreConversion,
            // Docs, but not affecting
            (true, _, false) => GuideRequirement::RunInParallelWithLibreConversion,
        }
    }

    /// Creates a new [`SizeGuide`].\
    /// all_data: slice with all pdfs (converted beforehand or not) that will be needed for the guide.
    pub fn new(all_data: &mut [Indexed<PdfResult<Data>>], parameters: &Parameters) -> Self {
        let fallback = parameters.image_page_fallback_size.to_custom_size();
        if parameters.force_image_page_fallback_size {
            return SizeGuide {
                map: Default::default(),
                fallback,
            };
        }
        if !all_data.is_sorted() {
            all_data.sort_unstable();
        }
        // Images before any sized element take the size of the first one's first page.
        let leading = all_data
            .iter()
            .find_map(|d| match d.value() {
                Ok(Data::Document(doc)) => doc.first_page_size().ok(),
                _ => None,
            })
            .unwrap_or(fallback);
        let mut size_map: Vec<CustomPage> = vec![];
        for ind_res in all_data.iter() {
            match ind_res.value() {
                Err(_) => continue,
                Ok(data) => match data {
                    Data::Image(_) | Data::LoadableImage(_) => {
                        let last_val = size_map.last().unwrap_or(&leading);
                        size_map.resize(ind_res.index() + 1, *last_val);
                    } // there should be no images here anyway
                    Data::Document(loaded_document) => {
                        // get the last value in map
                        let last_val = size_map.last().unwrap_or(&leading);
                        // propagate it until the index of the current item
                        size_map.resize(ind_res.index(), *last_val);
                        // if this document has size, append it
                        // TODO can document not have a size?
                        if let Ok(curr) = loaded_document.last_page_size() {
                            size_map.push(curr);
                        }
                    }
                },
            }
        }
        SizeGuide {
            map: size_map,
            fallback,
        }
    }

    pub fn get_size(&self, index: usize) -> CustomPage {
        if index >= self.map.len() {
            // fail-safe - if we try to get an index that goes further than the map, we take the last value.
            return *self.map.last().unwrap_or(&self.fallback);
        }
        *self.map.get(index).unwrap_or(&self.fallback)
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn indexise(paths: &[SourcePath]) -> Vec<Indexed<SourcePath>> {
        paths
            .iter()
            .enumerate()
            .map(|(index, value)| Indexed::new(index, value.clone()))
            .collect()
    }
    fn pdf() -> SourcePath {
        SourcePath::Pdf(Default::default())
    }
    fn image() -> SourcePath {
        SourcePath::Image(Default::default())
    }
    fn libre() -> SourcePath {
        SourcePath::LibreDocument(Default::default())
    }
    fn params() -> Parameters {
        Parameters {
            force_image_page_fallback_size: false,
            ..Default::default()
        }
    }

    #[test]
    fn test_can_create_guide_only_images() {
        let source_paths = indexise(&[image(), image(), image()]);
        assert_eq!(
            SizeGuide::need_to_wait_for_pdf_threads(&source_paths, &params()),
            GuideRequirement::SizeInformationNotNeeded
        )
    }

    #[test]
    fn test_can_create_guide_only_images_and_pdfs() {
        let source_paths = indexise(&[pdf(), image(), image(), image()]);
        assert_eq!(
            SizeGuide::need_to_wait_for_pdf_threads(&source_paths, &params()),
            GuideRequirement::SizeInformationNotNeeded
        )
    }

    #[test]
    fn test_can_create_guide_docs_after_images() {
        let source_paths = indexise(&[libre(), image(), image(), image()]);
        assert_eq!(
            SizeGuide::need_to_wait_for_pdf_threads(&source_paths, &params()),
            GuideRequirement::WaitForLibreConversion
        )
    }

    #[test]
    fn test_can_create_guide_docs_after_images_forced_fallback() {
        let source_paths = indexise(&[libre(), image(), image(), image()]);
        assert_eq!(
            SizeGuide::need_to_wait_for_pdf_threads(
                &source_paths,
                &Parameters {
                    force_image_page_fallback_size: true,
                    ..Default::default()
                }
            ),
            GuideRequirement::SizeInformationNotNeeded
        )
    }

    #[test]
    fn test_can_create_guide_libre_after_leading_images() {
        let source_paths = indexise(&[image(), image(), image(), libre()]);
        assert_eq!(
            SizeGuide::need_to_wait_for_pdf_threads(&source_paths, &params()),
            GuideRequirement::WaitForLibreConversion
        )
    }

    #[test]
    fn test_can_create_guide_libre_then_pdf_after_leading_image() {
        let source_paths = indexise(&[image(), libre(), pdf()]);
        assert_eq!(
            SizeGuide::need_to_wait_for_pdf_threads(&source_paths, &params()),
            GuideRequirement::WaitForLibreConversion
        )
    }

    #[test]
    fn test_can_create_guide_pdf_then_libre_after_leading_image() {
        let source_paths = indexise(&[image(), pdf(), libre()]);
        assert_eq!(
            SizeGuide::need_to_wait_for_pdf_threads(&source_paths, &params()),
            GuideRequirement::RunInParallelWithLibreConversion
        )
    }

    #[test]
    fn test_can_create_guide_libre_after_leading_image_forced_fallback() {
        let source_paths = indexise(&[image(), libre()]);
        assert_eq!(
            SizeGuide::need_to_wait_for_pdf_threads(
                &source_paths,
                &Parameters {
                    force_image_page_fallback_size: true,
                    ..Default::default()
                }
            ),
            GuideRequirement::SizeInformationNotNeeded
        )
    }
}
