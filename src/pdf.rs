//! Gộp các file PDF (mỗi tài liệu một file do Excel xuất) thành một file theo batch.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use lopdf::{Dictionary, Document, Error, Object, ObjectId, dictionary};

use crate::jobs::PrintJob;
use crate::tr;

/// Một file PDF gộp: đường dẫn đích và chỉ số các job (theo thứ tự) nằm trong file.
#[derive(Debug, PartialEq, Eq)]
pub struct MergedFile {
    pub path: PathBuf,
    pub jobs: Vec<usize>,
}

/// Thay ký tự không dùng được trong tên file Windows bằng `_`.
pub fn safe_file_name(name: &str) -> String {
    const INVALID: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    name.chars()
        .map(|c| {
            if INVALID.contains(&c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// Nhóm job theo batch + SKU (giữ thứ tự xuất hiện), mỗi nhóm là file `<batch>_<SKU>.pdf`.
pub fn merged_files(jobs: &[PrintJob], folder: &Path) -> Vec<MergedFile> {
    let mut files: Vec<(String, String, MergedFile)> = Vec::new();
    for (index, job) in jobs.iter().enumerate() {
        if let Some((_, _, file)) = files
            .iter_mut()
            .find(|(batch, sku, _)| *batch == job.batch && *sku == job.sku)
        {
            file.jobs.push(index);
            continue;
        }
        let name = safe_file_name(&format!("{}_{}.pdf", job.batch, job.sku));
        files.push((
            job.batch.clone(),
            job.sku.clone(),
            MergedFile {
                path: folder.join(name),
                jobs: vec![index],
            },
        ));
    }
    files.into_iter().map(|(_, _, file)| file).collect()
}

/// Số trang của một file PDF.
pub fn page_count(path: &Path) -> Result<usize, String> {
    Document::load(path)
        .map(|doc| doc.get_pages().len())
        .map_err(|e| {
            tr!(
                "Không đọc được PDF {}: {e}",
                "Could not read PDF {}: {e}",
                path.display()
            )
        })
}

/// Lấy thuộc tính trang được kế thừa từ cây Pages (MediaBox, Resources...).
fn inherited(doc: &Document, page: ObjectId, key: &[u8]) -> lopdf::Result<Option<Object>> {
    let mut current = page;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current) {
            return Err(Error::ReferenceCycle(current));
        }
        let node = doc.get_dictionary(current)?;
        if let Ok(value) = node.get(key) {
            match doc.dereference(value) {
                Ok((_, Object::Null)) | Err(Error::ObjectNotFound(_)) => {}
                Ok(_) => return Ok(Some(value.clone())),
                Err(error) => return Err(error),
            }
        }
        match node.get(b"Parent") {
            Err(_) | Ok(Object::Null) => return Ok(None),
            Ok(parent) => current = parent.as_reference()?,
        }
    }
}

/// Chép các thuộc tính kế thừa vào chính trang để trang đứng độc lập trong cây Pages mới.
fn materialize(doc: &Document, page: ObjectId) -> lopdf::Result<Dictionary> {
    let mut dict = doc.get_dictionary(page)?.clone();
    let media =
        inherited(doc, page, b"MediaBox")?.ok_or_else(|| Error::DictKey("MediaBox".to_string()))?;
    let crop = inherited(doc, page, b"CropBox")?.unwrap_or_else(|| media.clone());
    let resources = inherited(doc, page, b"Resources")?
        .unwrap_or_else(|| Object::Dictionary(Dictionary::new()));
    let rotate = inherited(doc, page, b"Rotate")?.unwrap_or(Object::Integer(0));
    dict.set("MediaBox", media);
    dict.set("CropBox", crop);
    dict.set("Resources", resources);
    dict.set("Rotate", rotate);
    Ok(dict)
}

/// Gộp các tài liệu theo đúng thứ tự, giữ thứ tự trang của từng tài liệu.
pub fn merge_documents(documents: Vec<Document>) -> lopdf::Result<Document> {
    let mut merged = Document::with_version("1.7");
    let pages_id = merged.new_object_id();
    let mut next_id = merged.max_id + 1;
    let mut kids = Vec::new();
    for mut doc in documents {
        for page in doc.get_pages().into_values() {
            let dict = materialize(&doc, page)?;
            doc.objects.insert(page, Object::Dictionary(dict));
        }
        doc.renumber_objects_with(next_id);
        next_id = doc.max_id + 1;
        let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
        for (id, object) in doc.objects {
            match object.type_name().unwrap_or(b"") {
                b"Catalog" | b"Pages" | b"Outlines" | b"Outline" => {}
                _ => {
                    merged.objects.insert(id, object);
                }
            }
        }
        for page in pages {
            if let Some(Object::Dictionary(dict)) = merged.objects.get_mut(&page) {
                dict.set("Parent", pages_id);
                kids.push(Object::Reference(page));
            }
        }
    }
    let count = kids.len() as i64;
    merged.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
    );
    merged.max_id = next_id - 1;
    let catalog = merged.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    merged.trailer.set("Root", catalog);
    merged.prune_objects();
    merged.renumber_objects();
    Ok(merged)
}

/// Gộp các file PDF thành `output`; ghi file tạm `.part` rồi đổi tên để không để lại file dở.
pub fn merge(inputs: &[PathBuf], output: &Path) -> Result<(), String> {
    let mut documents = Vec::new();
    for input in inputs {
        documents.push(Document::load(input).map_err(|e| {
            tr!(
                "Không đọc được PDF {}: {e}",
                "Could not read PDF {}: {e}",
                input.display()
            )
        })?);
    }
    let mut merged = merge_documents(documents).map_err(|e| {
        tr!(
            "Không gộp được PDF {}: {e}",
            "Could not merge PDF {}: {e}",
            output.display()
        )
    })?;
    merged.compress();
    let part = output.with_extension("pdf.part");
    let saved = merged.save(&part).map(drop).map_err(|e| e.to_string());
    let saved = saved.and_then(|_| std::fs::rename(&part, output).map_err(|e| e.to_string()));
    saved.map_err(|e| {
        let _ = std::fs::remove_file(&part);
        tr!(
            "Không ghi được PDF {}: {e}",
            "Could not write PDF {}: {e}",
            output.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::Stream;
    use lopdf::content::{Content, Operation};

    fn document(texts: &[&str]) -> Document {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier",
        });
        let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
        let mut kids = Vec::new();
        for text in texts {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 24.into()]),
                    Operation::new("Td", vec![100.into(), 600.into()]),
                    Operation::new("Tj", vec![Object::string_literal(*text)]),
                    Operation::new("ET", vec![]),
                ],
            };
            let stream = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
            kids.push(Object::Reference(doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages_id, "Contents" => stream,
            })));
        }
        let count = kids.len() as i64;
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => count,
                "Resources" => resources,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        doc
    }

    #[test]
    fn merges_pages_in_document_order() {
        let mut merged = merge_documents(vec![document(&["A1", "A2"]), document(&["B1"])]).unwrap();
        let mut bytes = Vec::new();
        merged.save_to(&mut bytes).unwrap();
        let reopened = Document::load_mem(&bytes).unwrap();
        assert_eq!(reopened.get_pages().len(), 3);
        for (page, text) in [(1, "A1"), (2, "A2"), (3, "B1")] {
            assert_eq!(reopened.extract_text(&[page]).unwrap().trim(), text);
        }
    }

    #[test]
    fn merge_writes_file() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.pdf");
        let b = dir.path().join("b.pdf");
        document(&["A"]).save(&a).unwrap();
        document(&["B", "C"]).save(&b).unwrap();
        let out = dir.path().join("out.pdf");
        merge(&[a, b], &out).unwrap();
        assert_eq!(Document::load(&out).unwrap().get_pages().len(), 3);
        assert!(!dir.path().join("out.pdf.part").exists());
    }

    fn job(batch: &str, sku: &str) -> PrintJob {
        serde_json::from_value(serde_json::json!({
            "sku": sku, "batch": batch, "document": "D", "name": "", "version": "A",
            "template": "", "template_hash": "", "check_version": false,
            "version_sheet": "", "version_cell": "", "sheets": [], "pages": [], "writes": [],
        }))
        .unwrap()
    }

    #[test]
    fn groups_jobs_by_batch_and_sku() {
        let jobs = [
            job("B1", "S1"),
            job("B2", "S2"),
            job("B1", "S1"),
            job("B/3", "S:3"),
        ];
        let files = merged_files(&jobs, Path::new(r"C:\out"));
        assert_eq!(
            files,
            vec![
                MergedFile {
                    path: PathBuf::from(r"C:\out\B1_S1.pdf"),
                    jobs: vec![0, 2]
                },
                MergedFile {
                    path: PathBuf::from(r"C:\out\B2_S2.pdf"),
                    jobs: vec![1]
                },
                MergedFile {
                    path: PathBuf::from(r"C:\out\B_3_S_3.pdf"),
                    jobs: vec![3]
                },
            ]
        );
    }
}
