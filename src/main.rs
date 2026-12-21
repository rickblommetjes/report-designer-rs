//! `rdrs`: inspect a Word report layout, round-trip it through WordCraft, apply one controlled
//! change, and compare the result with the original.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use report_designer_rs::bind;
use report_designer_rs::bytediff::ByteDiff;
use report_designer_rs::compare::Comparison;
use report_designer_rs::dataset::Dataset;
use report_designer_rs::engine;
use report_designer_rs::inventory::{Inventory, Severity};
use report_designer_rs::{edit, importable};

const USAGE: &str = "\
rdrs: experimental harness for Business Central Word report layouts

Usage:
  rdrs inspect <layout.docx> [--summary]
      Print an inventory of package parts, custom XML parts, relationships and
      content controls as JSON. --summary prints a short text overview instead.

  rdrs roundtrip <layout.docx> <output.docx> [--force]
      Load the layout with WordCraft, save it unchanged, and compare.

  rdrs modify <layout.docx> <output.docx> --paragraph <text> --font-size <points> [--force]
      Set the font size of the one body paragraph with exactly that text, and compare.

  rdrs render <layout.docx> <output.png> [--page <n>] [--scale <pixels per point>]
              [--fonts <directory>] [--force]
      Draw one page of the layout with WordCraft. Defaults: page 1, scale 2.
      --fonts adds the font files of a directory to the fonts used.

  rdrs pages <layout.docx> <output directory> [--data <dataset.xml>] [--raw-html]
             [--scale <pixels per point>] [--fonts <directory>]
      Draw every page as page-1.png, page-2.png, ... in the directory, which is created
      if needed, and print a JSON description of them. With --data, the layout is first
      filled with the dataset, in memory. A value that holds HTML is shown formatted
      (emphasis, line breaks, lists); with --raw-html its markup is shown as text.

  rdrs dataset <dataset.xml>
      Print the structure of a captured report dataset as JSON: data items, record
      counts and columns.

  rdrs fill <layout.docx> <dataset.xml> <output.docx> [--raw-html] [--force]
      Write a copy of the layout filled with the dataset and print what was bound as
      JSON. Exit status 1 when a binding selects nothing in the dataset.

  rdrs edit <layout.docx> <output.docx> --paragraph <text> --font-size <points> [--json] [--force]
      Set the font size of the one body paragraph with exactly that text by changing
      the layout's own XML, without WordCraft, and report every difference: what was
      edited, the structural comparison, and the differing bytes.

  rdrs importable <layout.docx> <output.docx> [--json] [--force]
      Remove what Business Central's layout import refuses: references to an external
      template. Reports what was removed. Not part of any edit.

  rdrs neutral <layout.docx>
      Read the package and write it with no edit; list anything that does not come
      out as it went in. Exit status 1 if there is such a thing.

  rdrs compare <before.docx> <after.docx> [--json] [--bytes]
      Compare two layouts structurally. --bytes lists the differing bytes of each
      package entry instead.

The input file is never written. An existing output is replaced only with --force.

Exit status: 0 when the structures a report depends on are preserved, 1 when they
are not, 2 on a usage or input error.";

struct Args {
    positional: Vec<String>,
    paragraph: Option<String>,
    fonts: Option<String>,
    data: Option<String>,
    font_size: Option<f32>,
    page: usize,
    scale: f32,
    summary: bool,
    json: bool,
    bytes: bool,
    raw_html: bool,
    force: bool,
}

fn parse(mut raw: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = Args {
        positional: Vec::new(),
        paragraph: None,
        fonts: None,
        data: None,
        font_size: None,
        page: 1,
        scale: 2.0,
        summary: false,
        json: false,
        bytes: false,
        raw_html: false,
        force: false,
    };
    while let Some(arg) = raw.next() {
        let mut value = |name: &str| raw.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--paragraph" => args.paragraph = Some(value("--paragraph")?),
            "--font-size" => {
                let text = value("--font-size")?;
                let points: f32 = text
                    .parse()
                    .map_err(|_| format!("--font-size: `{text}` is not a number"))?;
                if !(1.0..=1638.0).contains(&points) || (points * 2.0).fract() != 0.0 {
                    return Err(format!(
                        "--font-size: {points} is not a size Word accepts (1 to 1638, in half points)"
                    ));
                }
                args.font_size = Some(points);
            }
            "--fonts" => args.fonts = Some(value("--fonts")?),
            "--data" => args.data = Some(value("--data")?),
            "--page" => {
                let text = value("--page")?;
                args.page = text
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("--page: `{text}` is not a page number"))?;
            }
            "--scale" => {
                let text = value("--scale")?;
                args.scale = text
                    .parse()
                    .ok()
                    .filter(|s| (0.1..=8.0).contains(s))
                    .ok_or_else(|| format!("--scale: `{text}` is not between 0.1 and 8"))?;
            }
            "--summary" => args.summary = true,
            "--json" => args.json = true,
            "--bytes" => args.bytes = true,
            "--raw-html" => args.raw_html = true,
            "--force" => args.force = true,
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            _ => args.positional.push(arg),
        }
    }
    Ok(args)
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn inventory(path: &str, bytes: &[u8]) -> Result<Inventory, String> {
    Inventory::of(bytes).map_err(|e| format!("{path}: {e}"))
}

/// Refuses to write over the input, or over an existing file without `--force`.
fn output_path(input: &str, output: &str, force: bool) -> Result<PathBuf, String> {
    let out = Path::new(output);
    if out.exists() {
        let same = std::fs::canonicalize(input)
            .ok()
            .zip(std::fs::canonicalize(out).ok())
            .is_some_and(|(a, b)| a == b);
        if same {
            return Err(format!(
                "{output} is the input file; the original is never modified in place"
            ));
        }
        if !force {
            return Err(format!(
                "{output} already exists; pass --force to replace it"
            ));
        }
    }
    Ok(out.to_path_buf())
}

fn summary(inv: &Inventory) -> String {
    let s = &inv.summary;
    let mut out = format!(
        "Business Central layout: {}\nparts: {}  relationships: {}  custom XML parts: {}\ncontent controls: {} ({} bound, {} repeating sections, {} repeating items)\n",
        if s.business_central_layout {
            "yes"
        } else {
            "no"
        },
        s.entries,
        s.relationships,
        s.custom_xml_parts,
        s.content_controls,
        s.bound_content_controls,
        s.repeating_sections,
        s.repeating_section_items,
    );
    for part in &inv.custom_xml_parts {
        let what = match &part.business_central {
            Some(bc) => format!("dataset of report {} \"{}\"", bc.report_id, bc.report_name),
            None => part
                .root_element
                .clone()
                .unwrap_or_else(|| "unreadable".into()),
        };
        out.push_str(&format!(
            "  {}: {what}, store {}\n",
            part.part,
            part.item_id.as_deref().unwrap_or("(none)")
        ));
    }
    for warning in &inv.warnings {
        let severity = match warning.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        };
        out.push_str(&format!(
            "{severity}: {} [{}] {}\n",
            warning.code, warning.part, warning.message
        ));
    }
    out
}

fn finish(comparison: &Comparison, json: bool) -> Result<ExitCode, String> {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(comparison).map_err(|e| e.to_string())?
        );
    } else {
        print!("{}", comparison.report());
    }
    Ok(if comparison.report_structures_preserved {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

/// Writes what the engine produced and compares it with the input.
fn save_and_compare(
    input: &str,
    original: &[u8],
    output: &Path,
    result: Vec<u8>,
    json: bool,
) -> Result<ExitCode, String> {
    let before = inventory(input, original)?;
    std::fs::write(output, &result).map_err(|e| format!("{}: {e}", output.display()))?;
    let after = inventory(&output.display().to_string(), &result)?;
    finish(&Comparison::of(&before, &after), json)
}

fn run() -> Result<ExitCode, String> {
    let mut raw = std::env::args().skip(1);
    let command = raw.next().unwrap_or_default();
    let args = parse(raw)?;
    let expect = |count: usize| {
        if args.positional.len() == count {
            Ok(())
        } else {
            Err(format!("`{command}` takes {count} file argument(s)"))
        }
    };
    match command.as_str() {
        "inspect" => {
            expect(1)?;
            let inv = inventory(&args.positional[0], &read(&args.positional[0])?)?;
            if args.summary {
                print!("{}", summary(&inv));
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&inv).map_err(|e| e.to_string())?
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        "roundtrip" => {
            expect(2)?;
            let (input, output) = (
                &args.positional[0],
                output_path(&args.positional[0], &args.positional[1], args.force)?,
            );
            let original = read(input)?;
            let result = engine::round_trip(&original).map_err(|e| e.to_string())?;
            save_and_compare(input, &original, &output, result, args.json)
        }
        "modify" => {
            expect(2)?;
            let paragraph = args
                .paragraph
                .as_deref()
                .ok_or("modify needs --paragraph <text>")?;
            let points = args.font_size.ok_or("modify needs --font-size <points>")?;
            let (input, output) = (
                &args.positional[0],
                output_path(&args.positional[0], &args.positional[1], args.force)?,
            );
            let original = read(input)?;
            let result = engine::set_paragraph_font_size(&original, paragraph, points)
                .map_err(|e| e.to_string())?;
            save_and_compare(input, &original, &output, result, args.json)
        }
        "render" => {
            expect(2)?;
            let (input, output) = (
                &args.positional[0],
                output_path(&args.positional[0], &args.positional[1], args.force)?,
            );
            if let Some(dir) = &args.fonts {
                let (loaded, skipped) = engine::load_fonts(Path::new(dir));
                println!("{loaded} font files loaded from {dir}, {skipped} skipped");
            }
            let image = engine::render_page(&read(input)?, args.page, args.scale)
                .map_err(|e| e.to_string())?;
            std::fs::write(&output, &image.png)
                .map_err(|e| format!("{}: {e}", output.display()))?;
            println!(
                "page {} of {}: {}x{} pixels",
                args.page, image.pages, image.width, image.height
            );
            Ok(ExitCode::SUCCESS)
        }
        "pages" => {
            expect(2)?;
            let (input, directory) = (&args.positional[0], Path::new(&args.positional[1]));
            if let Some(dir) = &args.fonts {
                engine::load_fonts(Path::new(dir));
            }
            let layout = read(input)?;
            let mut timings = serde_json::Map::new();
            let mut time = |name: &str, since: Instant| {
                timings.insert(name.into(), (since.elapsed().as_secs_f64() * 1000.0).into())
            };
            let mut binding = None;
            let document = match &args.data {
                Some(path) => {
                    let start = Instant::now();
                    let dataset =
                        Dataset::parse(&read(path)?).map_err(|e| format!("{path}: {e}"))?;
                    time("dataset", start);
                    let start = Instant::now();
                    let filled = bind::fill_with(
                        &layout,
                        &dataset,
                        &bind::Options {
                            format_html: !args.raw_html,
                        },
                    )
                    .map_err(|e| e.to_string())?;
                    time("binding", start);
                    binding = Some(filled.report);
                    filled.docx
                }
                None => layout,
            };
            let start = Instant::now();
            let rendering =
                engine::render_pages(&document, args.scale).map_err(|e| e.to_string())?;
            time("rendering", start);
            std::fs::create_dir_all(directory)
                .map_err(|e| format!("{}: {e}", directory.display()))?;
            let mut pages = Vec::new();
            for (index, image) in rendering.pages.iter().enumerate() {
                let file = format!("page-{}.png", index + 1);
                std::fs::write(directory.join(&file), &image.png)
                    .map_err(|e| format!("{file}: {e}"))?;
                pages.push(
                    serde_json::json!({"file": file, "width": image.width, "height": image.height}),
                );
            }
            let fonts: Vec<_> = rendering
                .substituted_fonts
                .iter()
                .map(|(requested, used)| serde_json::json!({"requested": requested, "used": used}))
                .collect();
            println!(
                "{}",
                serde_json::json!({"scale": args.scale, "pages": pages, "substituted_fonts": fonts, "binding": binding, "timings_ms": timings})
            );
            Ok(ExitCode::SUCCESS)
        }
        "dataset" => {
            expect(1)?;
            let path = &args.positional[0];
            let dataset = Dataset::parse(&read(path)?).map_err(|e| format!("{path}: {e}"))?;
            let description = serde_json::json!({"report": dataset.report, "namespace": dataset.namespace, "structure": dataset.describe()});
            println!(
                "{}",
                serde_json::to_string_pretty(&description).map_err(|e| e.to_string())?
            );
            Ok(ExitCode::SUCCESS)
        }
        "fill" => {
            expect(3)?;
            let (input, data) = (&args.positional[0], &args.positional[1]);
            let output = output_path(input, &args.positional[2], args.force)?;
            let dataset = Dataset::parse(&read(data)?).map_err(|e| format!("{data}: {e}"))?;
            let filled = bind::fill_with(
                &read(input)?,
                &dataset,
                &bind::Options {
                    format_html: !args.raw_html,
                },
            )
            .map_err(|e| e.to_string())?;
            std::fs::write(&output, &filled.docx)
                .map_err(|e| format!("{}: {e}", output.display()))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&filled.report).map_err(|e| e.to_string())?
            );
            Ok(if filled.report.unresolved.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        "edit" => {
            expect(2)?;
            let paragraph = args
                .paragraph
                .as_deref()
                .ok_or("edit needs --paragraph <text>")?;
            let points = args.font_size.ok_or("edit needs --font-size <points>")?;
            let (input, output) = (
                &args.positional[0],
                output_path(&args.positional[0], &args.positional[1], args.force)?,
            );
            let original = read(input)?;
            let edited = edit::set_paragraph_font_size(&original, paragraph, points)
                .map_err(|e| e.to_string())?;
            std::fs::write(&output, &edited.docx)
                .map_err(|e| format!("{}: {e}", output.display()))?;
            let comparison = Comparison::of(
                &inventory(input, &original)?,
                &inventory(&output.display().to_string(), &edited.docx)?,
            );
            let bytes = ByteDiff::of(&original, &edited.docx).map_err(|e| e.to_string())?;
            if args.json {
                let all = serde_json::json!({"edit": edited.report, "comparison": comparison, "bytes": bytes});
                println!(
                    "{}",
                    serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?
                );
            } else {
                let report = &edited.report;
                println!(
                    "paragraph {} of {}: {} text runs, {} properties changed",
                    report.paragraph,
                    report.part,
                    report.runs,
                    report.changes.len()
                );
                for change in &report.changes {
                    println!(
                        "  run {} {}: {} -> {}",
                        change.run,
                        change.property,
                        change.before.as_deref().unwrap_or("(none)"),
                        change.after
                    );
                }
                print!("{}{}", comparison.report(), bytes.report());
            }
            Ok(if comparison.report_structures_preserved {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        "importable" => {
            expect(2)?;
            let (input, output) = (
                &args.positional[0],
                output_path(&args.positional[0], &args.positional[1], args.force)?,
            );
            let result =
                importable::remove_external_templates(&read(input)?).map_err(|e| e.to_string())?;
            std::fs::write(&output, &result.docx)
                .map_err(|e| format!("{}: {e}", output.display()))?;
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&result.removed).map_err(|e| e.to_string())?
                );
            } else if result.removed.is_empty() {
                println!("nothing to remove");
            } else {
                for removal in &result.removed {
                    println!("removed from {}: {}", removal.part, removal.markup);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "neutral" => {
            expect(1)?;
            let problems =
                edit::null_edit_problems(&read(&args.positional[0])?).map_err(|e| e.to_string())?;
            for problem in &problems {
                println!("{problem}");
            }
            if problems.is_empty() {
                println!("unchanged");
            }
            Ok(if problems.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        "compare" if args.bytes => {
            expect(2)?;
            let diff = ByteDiff::of(&read(&args.positional[0])?, &read(&args.positional[1])?)
                .map_err(|e| e.to_string())?;
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&diff).map_err(|e| e.to_string())?
                );
            } else {
                print!("{}", diff.report());
            }
            Ok(if diff.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        "compare" => {
            expect(2)?;
            let before = inventory(&args.positional[0], &read(&args.positional[0])?)?;
            let after = inventory(&args.positional[1], &read(&args.positional[1])?)?;
            finish(&Comparison::of(&before, &after), args.json)
        }
        "" | "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("unknown command `{other}`")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(message) => {
            eprintln!("rdrs: {message}\nRun `rdrs help` for usage.");
            ExitCode::from(2)
        }
    }
}
