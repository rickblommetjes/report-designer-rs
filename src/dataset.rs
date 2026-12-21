//! A captured Business Central report dataset.
//!
//! The dataset is held in the shape a Word layout binds to: a `NavWordReportXmlPart` element in
//! the report's namespace, with one child element per data item record and per column. Nothing
//! here knows about Word markup or about the renderer.

use serde::Serialize;

use crate::Error;
use crate::inventory::{BcDataset, bc_dataset};
use crate::xml::{self, Element};

#[derive(Debug, Clone)]
pub struct Dataset {
    pub root: Element,
    pub report: BcDataset,
}

/// A data item: how many records it has under its parent records, and what they hold.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct DataItem {
    pub name: String,
    /// Records across all parent records.
    pub records: usize,
    pub fields: Vec<Field>,
    pub data_items: Vec<DataItem>,
}

/// A column. A record where the column is absent is `records - present`: missing, which is not
/// the same as present and empty.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    /// Records that have the column.
    pub present: usize,
    /// Of those, the ones where it is empty.
    pub empty: usize,
}

impl Dataset {
    pub fn parse(bytes: &[u8]) -> Result<Dataset, Error> {
        let root = xml::parse(bytes)
            .map_err(|e| Error::Data(format!("the file is not well-formed XML: {e}")))?;
        match bc_dataset(&root) {
            Some(report) => Ok(Dataset { root, report }),
            None if root.local == "ReportDataSet" => Err(Error::Data(
                "this is a report dataset as `Send to… XML Document` writes it (root `ReportDataSet`); only the Word XML part shape is read so far".into(),
            )),
            None => Err(Error::Data(format!(
                "not a Business Central Word report dataset: the root is `{}`, expected `NavWordReportXmlPart` in a `urn:microsoft-dynamics-nav/reports/<name>/<id>/` namespace",
                root.name
            ))),
        }
    }

    /// The namespace layout bindings must use to reach this dataset.
    pub fn namespace(&self) -> &str {
        self.root.namespace.as_deref().unwrap_or_default()
    }

    /// The structure of the dataset: data items, their record counts and their columns.
    pub fn describe(&self) -> DataItem {
        let mut item = DataItem {
            name: self.root.local.clone(),
            ..Default::default()
        };
        add_record(&mut item, &self.root);
        item
    }
}

/// An element with child elements is a data item record; one without is a column.
fn add_record(item: &mut DataItem, record: &Element) {
    item.records += 1;
    for child in record.elements() {
        if child.elements().next().is_some() {
            let at = item
                .data_items
                .iter()
                .position(|d| d.name == child.local)
                .unwrap_or_else(|| {
                    item.data_items.push(DataItem {
                        name: child.local.clone(),
                        ..Default::default()
                    });
                    item.data_items.len() - 1
                });
            add_record(&mut item.data_items[at], child);
        } else {
            let at = item
                .fields
                .iter()
                .position(|f| f.name == child.local)
                .unwrap_or_else(|| {
                    item.fields.push(Field {
                        name: child.local.clone(),
                        ..Default::default()
                    });
                    item.fields.len() - 1
                });
            item.fields[at].present += 1;
            item.fields[at].empty += usize::from(child.text().is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = "urn:microsoft-dynamics-nav/reports/Demo/50100/";

    #[test]
    fn structure_keeps_missing_apart_from_empty() {
        let xml = format!(
            r#"<NavWordReportXmlPart xmlns="{NS}"><Header><No>1</No><Line><Qty>2</Qty><Note/></Line><Line><Qty>3</Qty></Line></Header></NavWordReportXmlPart>"#
        );
        let dataset = Dataset::parse(xml.as_bytes()).unwrap();
        assert_eq!(
            (
                dataset.report.report_name.as_str(),
                dataset.report.report_id.as_str(),
                dataset.namespace()
            ),
            ("Demo", "50100", NS)
        );
        let header = &dataset.describe().data_items[0];
        assert_eq!(
            (
                header.name.as_str(),
                header.records,
                header.fields[0].present
            ),
            ("Header", 1, 1)
        );
        let line = &header.data_items[0];
        assert_eq!(line.records, 2);
        assert_eq!(
            line.fields,
            [
                Field {
                    name: "Qty".into(),
                    present: 2,
                    empty: 0
                },
                Field {
                    name: "Note".into(),
                    present: 1,
                    empty: 1
                }
            ]
        );
    }

    #[test]
    fn other_files_are_refused_with_a_reason() {
        let message = |xml: &str| Dataset::parse(xml.as_bytes()).unwrap_err().to_string();
        assert!(message("<NavWordReportXmlPart><a/>").contains("not well-formed"));
        assert!(message("<Sources xmlns='urn:x'/>").contains("the root is `{urn:x}Sources`"));
        assert!(
            message("<ReportDataSet name='x' id='1'/>").contains("only the Word XML part shape")
        );
    }
}
