//! A captured Business Central report dataset.
//!
//! The dataset is held in the shape a Word layout binds to: a `NavWordReportXmlPart` element in
//! the report's namespace, with one child element per data item record and per column. Two
//! files are read into it:
//!
//! - that shape itself, as the dataset part of a layout has it;
//! - what Business Central writes with "Send to… XML Document": a `ReportDataSet` with
//!   `DataItem` and `Column` elements that carry their names in a `name` attribute.
//!
//! Nothing here knows about Word markup or about the renderer.

use serde::Serialize;

use crate::Error;
use crate::inventory::{BcDataset, bc_dataset};
use crate::xml::{self, Element, Node};

#[derive(Debug, Clone)]
pub struct Dataset {
    pub root: Element,
    pub report: BcDataset,
    /// The namespace layout bindings must use to reach this dataset. An export from Business
    /// Central does not state it; it then counts as the dataset of any layout of the report
    /// with the same id.
    pub namespace: Option<String>,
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
            Some(report) => Ok(Dataset {
                namespace: root.namespace.clone(),
                root,
                report,
            }),
            None if root.name == "ReportDataSet" => from_export(&root),
            None => Err(Error::Data(format!(
                "not a Business Central report dataset: the root is `{}`, expected `ReportDataSet`, or `NavWordReportXmlPart` in a `urn:microsoft-dynamics-nav/reports/<name>/<id>/` namespace",
                root.name
            ))),
        }
    }

    /// The dataset with every element in `namespace`, for bindings written against it.
    pub fn in_namespace(&self, namespace: &str) -> Element {
        fn rename(element: &Element, namespace: &str) -> Element {
            Element {
                name: format!("{{{namespace}}}{}", element.local),
                namespace: Some(namespace.to_string()),
                local: element.local.clone(),
                attrs: Vec::new(),
                children: element
                    .children
                    .iter()
                    .map(|node| match node {
                        Node::Element(child) => Node::Element(rename(child, namespace)),
                        Node::Text(text) => Node::Text(text.clone()),
                    })
                    .collect(),
            }
        }
        rename(&self.root, namespace)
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

fn plain(local: &str, children: Vec<Node>) -> Element {
    Element {
        name: local.to_string(),
        namespace: None,
        local: local.to_string(),
        attrs: Vec::new(),
        children,
    }
}

/// Reads a `ReportDataSet`: `DataItems/DataItem[@name]` with `Columns/Column[@name]` and nested
/// `DataItems`. Other children of the root, such as `BCReportInformation`, already have the
/// shape of the Word part and are taken as they are.
fn from_export(root: &Element) -> Result<Dataset, Error> {
    let id = root
        .attr("id")
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Error::Data("the `ReportDataSet` has no report `id`".into()))?;
    let mut children = Vec::new();
    for child in root.elements() {
        if child.name == "DataItems" {
            records(child, &mut children)?;
        } else {
            children.push(Node::Element(child.clone()));
        }
    }
    let report = BcDataset {
        report_name: root.attr("name").unwrap_or_default().to_string(),
        report_id: id.to_string(),
    };
    Ok(Dataset {
        root: plain("NavWordReportXmlPart", children),
        report,
        namespace: None,
    })
}

fn records(data_items: &Element, out: &mut Vec<Node>) -> Result<(), Error> {
    for item in data_items.elements() {
        let name = |e: &Element| {
            e.attr("name")
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .ok_or_else(|| Error::Data(format!("a `{}` has no `name`", e.name)))
        };
        if item.name != "DataItem" {
            return Err(Error::Data(format!(
                "unexpected `{}` among data items",
                item.name
            )));
        }
        let mut children = Vec::new();
        for part in item.elements() {
            match part.name.as_str() {
                "Columns" => {
                    for column in part.elements() {
                        children.push(Node::Element(plain(
                            &name(column)?,
                            vec![Node::Text(column.text())],
                        )));
                    }
                }
                "DataItems" => records(part, &mut children)?,
                other => {
                    return Err(Error::Data(format!(
                        "unexpected `{other}` in data item `{}`",
                        name(item)?
                    )));
                }
            }
        }
        out.push(Node::Element(plain(&name(item)?, children)));
    }
    Ok(())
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
                dataset.namespace.as_deref()
            ),
            ("Demo", "50100", Some(NS))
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
        assert!(message("<ReportDataSet name='x'/>").contains("no report `id`"));
        assert!(message("<ReportDataSet id='1'><DataItems><DataItem><Columns/></DataItem></DataItems></ReportDataSet>").contains("a `DataItem` has no `name`"));
    }

    #[test]
    fn an_export_is_read_into_the_shape_layouts_bind_to() {
        // SYNTHETIC, in the structure of a "Send to… XML Document" export.
        let export = r#"<ReportDataSet name="Demo Report" id="50100"><BCReportInformation><ReportMetadata><ReportId>50100</ReportId></ReportMetadata></BCReportInformation><DataItems><DataItem name="Header" tableId="1"><Columns><Column name="No">1</Column><Column name="Note"></Column></Columns><DataItems><DataItem name="Line"><Columns><Column name="Qty">2</Column></Columns></DataItem><DataItem name="Line"><Columns><Column name="Qty">3</Column></Columns></DataItem></DataItems></DataItem></DataItems></ReportDataSet>"#;
        let dataset = Dataset::parse(export.as_bytes()).unwrap();
        assert_eq!(
            (
                dataset.report.report_id.as_str(),
                dataset.namespace.as_deref()
            ),
            ("50100", None)
        );
        let root = dataset.in_namespace(NS);
        assert_eq!(
            root.canonical().replace(&format!("{{{NS}}}"), ""),
            "<NavWordReportXmlPart><BCReportInformation><ReportMetadata><ReportId>50100</ReportId></ReportMetadata></BCReportInformation><Header><No>1</No><Note/><Line><Qty>2</Qty></Line><Line><Qty>3</Qty></Line></Header></NavWordReportXmlPart>"
        );
        let header = &dataset.describe().data_items[1];
        assert_eq!(
            (
                header.fields[1].present,
                header.fields[1].empty,
                header.data_items[0].records
            ),
            (1, 1, 2)
        );
    }
}
