//     #[test]
//     fn it_works() {
//         let result = add(2, 2);
//         assert_eq!(result, 4);
//     }
// }
// #![feature(inherent_associated_types)]
pub mod data;
pub mod merger;
// mod documenter;
pub mod error;
mod pool;
pub use data::merge;
rust_i18n::i18n!();

pub(crate) fn conditional_slow_down() {
    if cfg!(feature = "slowly") {
        std::thread::sleep(std::time::Duration::from_millis(1000));
    }
}
#[cfg(test)]
mod tests {
    use pdfuse_utils::Indexed;
    use regex::Regex;
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process::{Command, Stdio},
    };
    const MEDIABOX_PATTERN: &str = r"(?m)^(?:Page\s+\d+\s+)?MediaBox.*\s(?P<W>\d+\.\d\d)\s+(?P<H>\d+\.\d\d)";
    use pdfuse_parameters::{
        path::{SafePath, SourcePath},
        Parameters,
    };
    use pdfuse_sizing::{
        paper::{CustomPage, IsoPaper, Page, UsPaper},
        Size, TransposableSize,
    };

    use super::*;
    fn get_path_crate() -> SafePath {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert!(path.exists());
        path.into()
    }
    fn get_path_workspace() -> SafePath {
        get_path_crate().join("..")
    }
    fn run_command(path: &Path, page: usize) -> anyhow::Result<Page> {
        assert!(cfg!(windows));
        let exe = "pdfinfo";
        let output: std::process::Output = Command::new(exe)
            .arg(path)
            .arg("-box")
            .arg("-f")
            .arg((page + 1).to_string())
            .arg("-l")
            .arg((page + 1).to_string())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()?;
        let output_str = String::from_utf8_lossy(&output.stdout).to_string();
        let reggy = Regex::new(MEDIABOX_PATTERN).expect("Regex dead");
        let media_captures = reggy.captures(&output_str).unwrap();
        let w = media_captures.name("W").expect("Width missing").as_str();
        let h = media_captures.name("H").expect("Height missing").as_str();
        let parse_str = format!("{}pt x {}pt", w, h);
        let size = Page::try_from_string(&parse_str);
        Ok(size.expect("Must be able to parse the string"))
    }
    // fn get_objective_page_sizes(path: &Path, number_pages: i32) -> Vec<Page> {
    //     let mut sizes: Vec<Page> = vec![];
    //     for p in 0..number_pages {
    //         sizes.push(run_command(path, p).unwrap());
    //     }
    //     sizes
    // }

    #[test]
    fn can_merge_pdfs() {
        pdfuse_utils::init_logger();
        let temp: SafePath = env::temp_dir().join("can_merge_pdfs_test.pdf").into();
        if fs::exists(&temp).expect("Can't check file") {
            let _ = fs::remove_file(&temp);
        }
        let path = get_path_workspace().join("test_items").join("single_pdfs");
        let input: Vec<(&str, Page)> = vec![
            (
                "100x100cm.pdf",
                Page::Custom(CustomPage::from_centimeters(100, 100)),
            ),
            ("A3.pdf", Page::Standard(IsoPaper::a(3))),
            (
                "A3Transposed.pdf",
                Page::Standard(IsoPaper::a_transposed(3)),
            ),
            ("A4.pdf", Page::Standard(IsoPaper::a(4))),
            (
                "A4Transposed.pdf",
                Page::Standard(IsoPaper::a_transposed(4)),
            ),
            ("Letter.pdf", Page::American(UsPaper::Letter)),
            (
                "LetterTransposed.pdf",
                Page::American(UsPaper::Letter).transposed(),
            ),
            (
                "Lorem30x10cm.pdf",
                Page::Custom(CustomPage::from_centimeters(30, 10)),
            ),
        ];
        let source: Vec<(Indexed<SourcePath>, Page)> = input
            .into_iter()
            .enumerate()
            .map(|enumpair| {
                (
                    Indexed::new(enumpair.0, SourcePath::Pdf(path.join(enumpair.1 .0))),
                    enumpair.1 .1,
                )
            })
            .collect();
        let params = Parameters {
            output_file: temp.clone(),
            ..Default::default()
        };
        merge(source.iter().map(|x| x.0.clone()).collect(), &params);
        for t in source {
            let size = run_command(temp.as_path(), t.0.index()).expect("Can't parse page size");
            assert_eq!(
                size.to_custom_size(),
                t.1.to_custom_size(),
                "Parsed size of {} does not equal {} (it's {})",
                t.0.file_name(),
                t.1.to_custom_size(),
                size
            );
        }
    }

    mod image_size_tests {
        use super::*;

        fn pdf(name: &str) -> SourcePath {
            SourcePath::Pdf(
                get_path_workspace().join("test_items").join("single_pdfs").join(name),
            )
        }

        fn image(name: &str) -> SourcePath {
            SourcePath::Image(get_path_workspace().join("test_items").join("images").join(name))
        }

        fn fallback() -> Page {
            Page::American(UsPaper::Letter)
        }

        fn merged_sizes(test: &str, sources: Vec<SourcePath>, force_fallback: bool) -> Vec<Page> {
            pdfuse_utils::init_logger();
            let output: SafePath = env::temp_dir().join(format!("{test}.pdf")).into();
            let _ = fs::remove_file(&output);
            let params = Parameters {
                output_file: output.clone(),
                image_page_fallback_size: fallback(),
                force_image_page_fallback_size: force_fallback,
                ..Default::default()
            };
            let indexed = sources
                .into_iter()
                .enumerate()
                .map(|(i, s)| Indexed::new(i, s))
                .collect();
            merge(indexed, &params);
            assert!(output.as_path().exists(), "Output was not written");
            let pages = lopdf::Document::load(output.as_path())
                .expect("Output must be loadable")
                .get_pages()
                .len();
            (0..pages)
                .map(|p| run_command(output.as_path(), p).expect("Can't parse page size"))
                .collect()
        }

        fn assert_sizes(actual: &[Page], expected: &[Page]) {
            let actual: Vec<_> = actual.iter().map(|p| p.to_custom_size()).collect();
            let expected: Vec<_> = expected.iter().map(|p| p.to_custom_size()).collect();
            assert_eq!(actual, expected);
        }

        fn lorem() -> Page {
            Page::Custom(CustomPage::from_centimeters(30, 10))
        }

        #[test]
        fn leading_image_inherits_next_pdf_size() {
            let sources = vec![image("large.png"), pdf("Lorem30x10cm.pdf"), image("cat1_vertical.jpg")];
            let sizes = merged_sizes("img_size_leading", sources, false);
            assert_sizes(&sizes, &[lorem(), lorem(), lorem()]);
        }

        #[test]
        fn leading_images_inherit_first_pdf_trailing_inherit_previous() {
            let sources = vec![
                image("large.png"),
                image("cat1_vertical.jpg"),
                pdf("A3.pdf"),
                pdf("A4.pdf"),
                image("large.png"),
            ];
            let sizes = merged_sizes("img_size_mixed", sources, false);
            let a3 = Page::Standard(IsoPaper::a(3));
            let a4 = Page::Standard(IsoPaper::a(4));
            assert_sizes(&sizes, &[a3, a3, a3, a4, a4]);
        }

        #[test]
        fn only_images_use_fallback() {
            let sources = vec![image("large.png"), image("cat1_vertical.jpg")];
            let sizes = merged_sizes("img_size_only_images", sources, false);
            assert_sizes(&sizes, &[fallback(), fallback()]);
        }

        #[test]
        fn forced_fallback_ignores_pdf_sizes() {
            let sources = vec![image("large.png"), pdf("A3.pdf"), image("large.png")];
            let sizes = merged_sizes("img_size_forced", sources, true);
            assert_sizes(
                &sizes,
                &[fallback(), Page::Standard(IsoPaper::a(3)), fallback()],
            );
        }
    }

    mod bookmark_tests {
        use super::*;
        use lopdf::{dictionary, Bookmark, Document, Object};
        use pdfuse_parameters::Bookmarks;

        type Entry = (usize, String, usize);

        fn entry(level: usize, title: &str, page: usize) -> Entry {
            (level, title.to_string(), page)
        }

        fn single_pdf(name: &str) -> SourcePath {
            SourcePath::Pdf(
                get_path_workspace()
                    .join("test_items")
                    .join("single_pdfs")
                    .join(name),
            )
        }

        fn image(name: &str) -> SourcePath {
            SourcePath::Image(
                get_path_workspace()
                    .join("test_items")
                    .join("images")
                    .join(name),
            )
        }

        /// Two pages, outline "Chapter" (page 1) -> "Section" (page 2).
        fn outline_fixture(test: &str) -> SourcePath {
            let mut doc = Document::with_version("1.5");
            let pages_id = doc.new_object_id();
            let page_ids: Vec<_> = (0..2)
                .map(|_| {
                    doc.add_object(dictionary! {
                        "Type" => "Page",
                        "Parent" => pages_id,
                        "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
                    })
                })
                .collect();
            doc.objects.insert(
                pages_id,
                Object::Dictionary(dictionary! {
                    "Type" => "Pages",
                    "Kids" => page_ids.iter().map(|id| (*id).into()).collect::<Vec<Object>>(),
                    "Count" => 2,
                }),
            );
            let catalog_id = doc.add_object(dictionary! {
                "Type" => "Catalog",
                "Pages" => pages_id,
            });
            doc.trailer.set("Root", catalog_id);
            let chapter = doc.add_bookmark(
                Bookmark::new("Chapter".to_string(), [0.0, 0.0, 0.0], 0, page_ids[0]),
                None,
            );
            doc.add_bookmark(
                Bookmark::new("Section".to_string(), [0.0, 0.0, 0.0], 0, page_ids[1]),
                Some(chapter),
            );
            let outlines = doc.build_outline().expect("Outline must be built");
            if let Ok(Object::Dictionary(ref mut dict)) = doc.get_object_mut(catalog_id) {
                dict.set("Outlines", Object::Reference(outlines));
            }
            let path = env::temp_dir().join(format!("{test}_outline_fixture.pdf"));
            doc.save(&path).expect("Can't save the outline fixture");
            SourcePath::Pdf(path.into())
        }

        fn merge_and_read(test: &str, sources: Vec<SourcePath>, bookmarks: Bookmarks) -> Vec<Entry> {
            pdfuse_utils::init_logger();
            let output: SafePath = env::temp_dir().join(format!("{test}.pdf")).into();
            let _ = fs::remove_file(&output);
            let params = Parameters {
                output_file: output.clone(),
                bookmarks,
                ..Default::default()
            };
            let indexed = sources
                .into_iter()
                .enumerate()
                .map(|(i, s)| Indexed::new(i, s))
                .collect();
            merge(indexed, &params);
            assert!(output.as_path().exists(), "Output was not written");
            let doc = Document::load(output.as_path()).expect("Output must be loadable");
            match doc.get_toc() {
                Ok(toc) => {
                    assert!(toc.errors.is_empty(), "Unresolved bookmarks: {:?}", toc.errors);
                    toc.toc
                        .into_iter()
                        .map(|t| (t.level, t.title, t.page))
                        .collect()
                }
                Err(lopdf::Error::NoOutline | lopdf::Error::DictKey(_)) => vec![],
                Err(e) => panic!("Can't read bookmarks: {e}"),
            }
        }

        fn plain() -> Vec<SourcePath> {
            vec![single_pdf("A3.pdf"), single_pdf("A4.pdf"), single_pdf("Letter.pdf")]
        }

        #[test]
        fn bookmarks_default_is_index_name() {
            assert_eq!(Parameters::default().bookmarks, Bookmarks::IndexName);
        }

        #[test]
        fn bookmarks_none_plain_pdfs() {
            let toc = merge_and_read("bm_none_plain", plain(), Bookmarks::None);
            assert!(toc.is_empty(), "{toc:?}");
        }

        #[test]
        fn bookmarks_index_plain_pdfs() {
            let toc = merge_and_read("bm_index_plain", plain(), Bookmarks::Index);
            assert_eq!(toc, vec![entry(1, "0", 1), entry(1, "1", 2), entry(1, "2", 3)]);
        }

        #[test]
        fn bookmarks_name_plain_pdfs() {
            let toc = merge_and_read("bm_name_plain", plain(), Bookmarks::Name);
            assert_eq!(
                toc,
                vec![entry(1, "A3.pdf", 1), entry(1, "A4.pdf", 2), entry(1, "Letter.pdf", 3)]
            );
        }

        #[test]
        fn bookmarks_name_allows_duplicate_titles() {
            let sources = vec![single_pdf("A4.pdf"), single_pdf("A4.pdf")];
            let toc = merge_and_read("bm_name_duplicates", sources, Bookmarks::Name);
            assert_eq!(toc, vec![entry(1, "A4.pdf", 1), entry(1, "A4.pdf", 2)]);
        }

        #[test]
        fn bookmarks_index_name_plain_pdfs() {
            let toc = merge_and_read("bm_index_name_plain", plain(), Bookmarks::IndexName);
            assert_eq!(
                toc,
                vec![
                    entry(1, "0 - A3.pdf", 1),
                    entry(1, "1 - A4.pdf", 2),
                    entry(1, "2 - Letter.pdf", 3)
                ]
            );
        }

        #[test]
        fn bookmarks_none_keeps_input_outline() {
            let sources = vec![outline_fixture("bm_none_outline")];
            let toc = merge_and_read("bm_none_outline", sources, Bookmarks::None);
            assert_eq!(toc, vec![entry(1, "Chapter", 1), entry(2, "Section", 2)]);
        }

        #[test]
        fn bookmarks_index_nests_input_outline() {
            let sources = vec![
                single_pdf("A4.pdf"),
                outline_fixture("bm_index_outline"),
                outline_fixture("bm_index_outline_2"),
            ];
            let toc = merge_and_read("bm_index_outline", sources, Bookmarks::Index);
            assert_eq!(
                toc,
                vec![
                    entry(1, "0", 1),
                    entry(1, "1", 2),
                    entry(2, "Chapter", 2),
                    entry(3, "Section", 3),
                    entry(1, "2", 4),
                    entry(2, "Chapter", 4),
                    entry(3, "Section", 5),
                ]
            );
        }

        #[test]
        fn bookmarks_name_nests_input_outline() {
            let source = outline_fixture("bm_name_outline");
            let name = source.file_name();
            let toc = merge_and_read("bm_name_outline", vec![source], Bookmarks::Name);
            assert_eq!(
                toc,
                vec![entry(1, &name, 1), entry(2, "Chapter", 1), entry(3, "Section", 2)]
            );
        }

        #[test]
        fn bookmarks_index_name_nests_input_outline() {
            let source = outline_fixture("bm_index_name_outline");
            let title = format!("0 - {}", source.file_name());
            let toc = merge_and_read("bm_index_name_outline", vec![source], Bookmarks::IndexName);
            assert_eq!(
                toc,
                vec![entry(1, &title, 1), entry(2, "Chapter", 1), entry(3, "Section", 2)]
            );
        }

        fn images() -> Vec<SourcePath> {
            vec![image("large.png"), image("cat1_vertical.jpg")]
        }


        /// Outline "Heading" (no destination) -> "Child" (last page, if there is one).
        fn heading_fixture(test: &str, page_count: usize) -> SourcePath {
            let mut doc = Document::with_version("1.5");
            let pages_id = doc.new_object_id();
            let page_ids: Vec<_> = (0..page_count)
                .map(|_| {
                    doc.add_object(dictionary! {
                        "Type" => "Page",
                        "Parent" => pages_id,
                        "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
                    })
                })
                .collect();
            doc.set_object(
                pages_id,
                dictionary! {
                    "Type" => "Pages",
                    "Kids" => page_ids.iter().map(|id| (*id).into()).collect::<Vec<Object>>(),
                    "Count" => page_count as u32,
                },
            );
            let outlines_id = doc.new_object_id();
            let heading_id = doc.new_object_id();
            let mut child = dictionary! {
                "Title" => Object::string_literal("Child"),
                "Parent" => heading_id,
            };
            if let Some(&last) = page_ids.last() {
                child.set("Dest", vec![last.into(), "Fit".into()]);
            }
            let child_id = doc.add_object(child);
            doc.set_object(
                heading_id,
                dictionary! {
                    "Title" => Object::string_literal("Heading"),
                    "Parent" => outlines_id,
                    "First" => child_id,
                    "Last" => child_id,
                    "Count" => 1,
                },
            );
            doc.set_object(
                outlines_id,
                dictionary! { "First" => heading_id, "Last" => heading_id, "Count" => 2 },
            );
            let catalog_id = doc.add_object(dictionary! {
                "Type" => "Catalog",
                "Pages" => pages_id,
                "Outlines" => outlines_id,
            });
            doc.trailer.set("Root", catalog_id);
            let path = env::temp_dir().join(format!("{test}_heading_fixture.pdf"));
            doc.save(&path).expect("Can't save the heading fixture");
            SourcePath::Pdf(path.into())
        }

        #[test]
        fn bookmarks_heading_without_destination_lands_on_first_page() {
            let source = heading_fixture("bm_heading", 2);
            let toc = merge_and_read("bm_heading", vec![source], Bookmarks::None);
            assert_eq!(toc, vec![entry(1, "Heading", 1), entry(2, "Child", 2)]);
        }

        /// Neither a file bookmark nor the input's own outline has a page to point at.
        #[test]
        fn bookmarks_skip_input_without_pages() {
            let sources = vec![single_pdf("A4.pdf"), heading_fixture("bm_empty", 0)];
            let output: SafePath = env::temp_dir().join("bm_empty.pdf").into();
            let _ = fs::remove_file(&output);
            let params = Parameters {
                output_file: output.clone(),
                ..Default::default()
            };
            merge(
                sources.into_iter().enumerate().map(|(i, s)| Indexed::new(i, s)).collect(),
                &params,
            );
            let toc = Document::load(output.as_path())
                .expect("Output must be loadable")
                .get_toc()
                .expect("Output must have bookmarks");
            let titles: Vec<_> = toc.toc.iter().map(|t| (t.title.as_str(), t.page)).collect();
            assert_eq!(titles, [("0 - A4.pdf", 1)]);
            assert!(toc.errors.is_empty(), "{:?}", toc.errors);
        }

        #[test]
        fn bookmarks_image_bundle() {
            let cases = [
                (Bookmarks::None, vec![]),
                (Bookmarks::Index, vec![entry(1, "0", 1), entry(1, "1", 2)]),
                (
                    Bookmarks::Name,
                    vec![entry(1, "large.png", 1), entry(1, "cat1_vertical.jpg", 2)],
                ),
                (
                    Bookmarks::IndexName,
                    vec![entry(1, "0 - large.png", 1), entry(1, "1 - cat1_vertical.jpg", 2)],
                ),
            ];
            for (option, expected) in cases {
                let test = format!("bm_images_{option}");
                assert_eq!(merge_and_read(&test, images(), option), expected, "{option}");
            }
        }

        #[test]
        fn bookmarks_mixed_sources() {
            let sources = vec![
                single_pdf("A4.pdf"),
                outline_fixture("bm_mixed"),
                image("large.png"),
            ];
            let toc = merge_and_read("bm_mixed", sources, Bookmarks::IndexName);
            assert_eq!(toc.len(), 5, "{toc:?}");
            assert_eq!(toc[0], entry(1, "0 - A4.pdf", 1));
            assert_eq!(toc[1].0, 1);
            assert_eq!(&toc[2..4], &[entry(2, "Chapter", 2), entry(3, "Section", 3)]);
            assert_eq!(toc[4], entry(1, "2 - large.png", 4));
        }
    }
    
    mod page_tree_tests {
        use super::*;
        use lopdf::{dictionary, Dictionary, Document, Object};

        /// One page. `on_pages` goes on the Pages node, `on_page` on the page.
        /// The Pages node is its own Parent, which is a cycle.
        fn fixture(name: &str, on_pages: Dictionary, on_page: Dictionary) -> SourcePath {
            let mut doc = Document::with_version("1.5");
            let pages_id = doc.new_object_id();
            let mut page = on_page;
            page.set("Type", "Page");
            page.set("Parent", pages_id);
            let page_id = doc.add_object(page);
            let mut pages = on_pages;
            pages.set("Type", "Pages");
            pages.set("Parent", pages_id);
            pages.set("Kids", vec![Object::Reference(page_id)]);
            pages.set("Count", 1);
            doc.set_object(pages_id, pages);
            let catalog_id = doc.add_object(dictionary! {
                "Type" => "Catalog",
                "Pages" => pages_id,
            });
            doc.trailer.set("Root", catalog_id);
            let path = env::temp_dir().join(name);
            doc.save(&path).expect("Can't save the fixture");
            SourcePath::Pdf(path.into())
        }

        #[test]
        fn inherited_attributes_stay_with_their_own_document() {
            pdfuse_utils::init_logger();
            let media_box = |side: i64| -> Object { vec![0.into(), 0.into(), side.into(), side.into()].into() };
            let first = fixture(
                "tree_first.pdf",
                dictionary! { "Rotate" => 90 },
                dictionary! { "MediaBox" => media_box(100) },
            );
            let second = fixture(
                "tree_second.pdf",
                dictionary! { "MediaBox" => media_box(300) },
                Dictionary::new(),
            );
            let output: SafePath = env::temp_dir().join("tree_merged.pdf").into();
            let _ = fs::remove_file(&output);
            let params = Parameters {
                output_file: output.clone(),
                ..Default::default()
            };
            merge(vec![Indexed::new(0, first), Indexed::new(1, second)], &params);

            let doc = Document::load(output.as_path()).expect("Output must be loadable");
            let pages: Vec<_> = doc
                .page_iter()
                .map(|id| doc.get_dictionary(id).unwrap())
                .collect();
            assert_eq!(pages.len(), 2);
            assert_eq!(pages[0].get(b"Rotate").unwrap().as_i64().unwrap(), 90);
            assert!(!pages[1].has(b"Rotate"));
            assert_eq!(pages[1].get(b"MediaBox").unwrap(), &media_box(300));
            let root_id = pages[1].get(b"Parent").unwrap().as_reference().unwrap();
            let root = doc.get_dictionary(root_id).unwrap();
            assert!(!root.has(b"Rotate") && !root.has(b"MediaBox") && !root.has(b"Parent"));
        }
    }
}
