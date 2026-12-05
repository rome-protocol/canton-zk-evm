// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Rome Protocol
//! Renders ZisK's recurser circuit, `recurser/templates/aggregator.circom.tera` at the commit `PINS`
//! names as `ZISK_COMMIT`, with the fold's two templates and allow-list from `fold/ostia_fold.toml`,
//! as ZisK's `gen_recurser` renders it (`recurser/src/templates.rs:251-313` at that commit: the
//! same context, the circuits' `include` lines moved to the header).
//!
//! ```text
//! zk-fold-render stub  <template> <toml> <rootC words> <programVK words>
//! zk-fold-render match <template> <toml> <rootC words> <programVK words> <generated circuit>
//! ```
//!
//! `stub` prints the circuit with a stand-in for the two STARK verifiers, the way ZisK's own test
//! `recurser/tests/recurser_aggregator_circom_compile.rs` compiles it: each verifier only takes
//! the proof's 69 public values and the root it would check the proof under. `match` checks that a
//! circuit ZisK's setup generated is this rendering everywhere outside the verifiers' blocks. Words
//! are four comma-separated decimal field elements.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use tera::{Context, Tera};

/// ZisK's fixed user-publics width and the flag's slot (`recurser/src/templates.rs:27-32`).
const ZISK_PUBLICS: usize = 64;
const IS_VADCOP_FINAL_SLOT: usize = 0;

/// The stand-in verifier's file name and its four blocks, as ZisK's compile test writes them.
pub const STUB_VERIFIER_FILENAME: &str = "stub_verifier.circom";
const STUB_BLOCKS: [&str; 4] = [
    "    signal input a_sv_publics[69];\n    component vA = StubVerifier();",
    "    signal input b_sv_publics[69];\n    component vB = StubVerifier();",
    "    for (var i = 0; i < 69; i++) { vA.publics[i] <== a_sv_publics[i]; }",
    "    for (var i = 0; i < 69; i++) { vB.publics[i] <== b_sv_publics[i]; }",
];
/// Marks the four blocks in a rendering that `match` compares against a generated circuit.
const MARKS: [&str; 4] = ["\u{1}A\u{1}", "\u{1}B\u{1}", "\u{1}C\u{1}", "\u{1}D\u{1}"];
/// The file the setup's circuit includes for its verifiers (`recurser/src/setup/proving_key.rs:61`).
const SETUP_VERIFIER_FILENAME: &str = "vadcop_final_stark.verifier.circom";

/// What the toml of the fold names, read the way ZisK's resolver reads its keys.
struct Definition {
    aggregate: String,
    normalize: String,
    n_free: usize,
    n_publics_agg: usize,
}

fn value<'a>(toml: &'a str, key: &str) -> Result<&'a str, String> {
    let mut found = toml.lines().filter_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim())
    });
    let v = found.next().ok_or(format!("the toml has no {key}"))?;
    if found.next().is_some() {
        return Err(format!("the toml has {key} twice"));
    }
    Ok(v)
}

fn read_definition(toml_path: &Path) -> Result<Definition, String> {
    let toml =
        fs::read_to_string(toml_path).map_err(|e| format!("{}: {e}", toml_path.display()))?;
    let base = toml_path.parent().unwrap_or(Path::new("."));
    let body = |key: &str| -> Result<String, String> {
        let rel = value(&toml, key)?.trim_matches('"');
        let path: PathBuf = base.join(rel);
        fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    };
    let number = |key: &str| -> Result<usize, String> {
        value(&toml, key)?
            .parse()
            .map_err(|e| format!("{key}: {e}"))
    };
    Ok(Definition {
        aggregate: body("aggregate-publics")?,
        normalize: body("normalize-publics")?,
        n_free: number("free-inputs")?,
        n_publics_agg: number("n-publics-agg")?,
    })
}

/// A circuit body's `include` lines and the rest (`recurser/src/templates.rs:255-267`).
fn split_includes(body: &str) -> (Vec<String>, String) {
    let mut includes = Vec::new();
    let mut rest = String::with_capacity(body.len());
    for line in body.lines() {
        if line.trim_start().starts_with("include ") {
            includes.push(line.trim().to_string());
        } else {
            rest.push_str(line);
            rest.push('\n');
        }
    }
    (includes, rest)
}

fn words(s: &str) -> Result<Vec<String>, String> {
    let w: Vec<String> = s.split(',').map(|x| x.trim().to_string()).collect();
    if w.len() != 4 || w.iter().any(|x| x.parse::<u64>().is_err()) {
        return Err(format!("not four decimal words: {s}"));
    }
    Ok(w)
}

fn render(
    template: &str,
    def: &Definition,
    zisk_vk: &[String],
    program_vk: &[String],
    blocks: [&str; 4],
) -> Result<String, String> {
    // The fold has one program on its allow-list, so its NormalizePublics takes no programIndex
    // (ZisK requires one only with two or more programs, `recurser/src/templates.rs:106-118`).
    if def.normalize.contains("programIndex") {
        return Err("this renderer covers a NormalizePublics without programIndex".into());
    }
    let (mut includes, aggregate_body) = split_includes(&def.aggregate);
    let (inc, normalize_body) = split_includes(&def.normalize);
    includes.extend(inc);
    includes.dedup();
    let program_vks = vec![program_vk.to_vec()];

    let mut ctx = Context::new();
    ctx.insert("circuit_includes", &includes);
    ctx.insert("is_vadcop_final_slot", &IS_VADCOP_FINAL_SLOT);
    ctx.insert("root_c_vadcop_final_zisk", &zisk_vk);
    ctx.insert("aggregate_publics_template", &aggregate_body);
    ctx.insert("n_free", &def.n_free);
    ctx.insert("zisk_publics", &ZISK_PUBLICS);
    ctx.insert("n_publics_agg", &def.n_publics_agg);
    ctx.insert("n_programs", &program_vks.len());
    ctx.insert("program_vks", &program_vks);
    ctx.insert("program_index", &false);
    ctx.insert("normalize", &true);
    ctx.insert("normalize_body", &normalize_body);
    ctx.insert("define_stark_inputs_a", blocks[0]);
    ctx.insert("define_stark_inputs_b", blocks[1]);
    ctx.insert("assign_stark_inputs_a", blocks[2]);
    ctx.insert("assign_stark_inputs_b", blocks[3]);
    ctx.insert(
        "verifier_filename",
        if blocks == STUB_BLOCKS {
            STUB_VERIFIER_FILENAME
        } else {
            SETUP_VERIFIER_FILENAME
        },
    );

    let mut tera = Tera::default();
    tera.add_raw_template("t", template)
        .map_err(|e| format!("{e:?}"))?;
    tera.render("t", &ctx).map_err(|e| format!("{e:?}"))
}

/// Whether `generated` is the rendering with the four marked blocks filled in by something: it
/// starts with the text before the first block, ends with the text after the last, and holds the
/// text between the second and third block (everything between `define_b` and `assign_a`) once,
/// in between. The text between the first two and the last two blocks is a blank line or a line
/// break, so it says nothing and is not looked for.
fn matches(marked: &str, generated: &str) -> Result<(), String> {
    let mut pieces = Vec::new();
    let mut rest = marked;
    for m in MARKS {
        let (before, after) = rest
            .split_once(m)
            .ok_or("a block is not in the rendering")?;
        pieces.push(before);
        rest = after;
    }
    pieces.push(rest);
    let (head, middle, tail) = (pieces[0], pieces[2], pieces[4]);
    if !generated.starts_with(head) {
        return Err("the generated circuit differs before the verifiers' input blocks".into());
    }
    if !generated.ends_with(tail) {
        return Err("the generated circuit differs after the verifiers' blocks".into());
    }
    let inner = &generated[head.len()..generated.len() - tail.len()];
    if inner.matches(middle).count() != 1 {
        return Err("the generated circuit differs between the verifiers' blocks".into());
    }
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    let usage =
        "usage: zk-fold-render stub|match <template> <toml> <rootC> <programVK> [<generated>]";
    let (mode, rest) = args.split_first().ok_or(usage)?;
    if rest.len() < 4 {
        return Err(usage.into());
    }
    let template = fs::read_to_string(&rest[0]).map_err(|e| format!("{}: {e}", rest[0]))?;
    let def = read_definition(Path::new(&rest[1]))?;
    let (zisk_vk, program_vk) = (words(&rest[2])?, words(&rest[3])?);
    match (mode.as_str(), rest.len()) {
        ("stub", 4) => {
            print!(
                "{}",
                render(&template, &def, &zisk_vk, &program_vk, STUB_BLOCKS)?
            );
            Ok(())
        }
        ("match", 5) => {
            let generated =
                fs::read_to_string(&rest[4]).map_err(|e| format!("{}: {e}", rest[4]))?;
            let marked = render(&template, &def, &zisk_vk, &program_vk, MARKS)?;
            matches(&marked, &generated)?;
            println!("the generated circuit is the template's rendering with the fold's circuits");
            Ok(())
        }
        _ => Err(usage.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "{{ circuit_includes | join(sep=\"|\") }}\nhead {{ aggregate_publics_template }}\n{{ define_stark_inputs_a }}\n\n{{ define_stark_inputs_b }}\nmiddle {{ n_free }}\n{{ assign_stark_inputs_a }}\n{{ assign_stark_inputs_b }}\ntail {{ normalize_body }}";

    fn def() -> Definition {
        Definition {
            aggregate: "template AggregatePublics(n, m) {}\n".into(),
            normalize: "include \"x.circom\";\ntemplate NormalizePublics(n) {}\n".into(),
            n_free: 4,
            n_publics_agg: 17,
        }
    }

    #[test]
    fn includes_move_to_the_header_and_the_blocks_are_filled() {
        let w = words("1,2,3,4").unwrap();
        let out = render(T, &def(), &w, &w, STUB_BLOCKS).unwrap();
        assert!(out.starts_with("include \"x.circom\";\nhead template AggregatePublics"));
        assert!(out.contains("component vA = StubVerifier();"));
        assert!(!out.contains("tail include"));
    }

    #[test]
    fn match_takes_any_blocks_and_nothing_else() {
        let w = words("1,2,3,4").unwrap();
        let marked = render(T, &def(), &w, &w, MARKS).unwrap();
        let real = render(T, &def(), &w, &w, ["x\n\ny", "z", "u", "v\nw"]).unwrap();
        assert_eq!(matches(&marked, &real), Ok(()));
        let other = real.replace("middle 4", "middle 5");
        assert!(matches(&marked, &other).is_err());
        let other = real.replace("head template", "head  template");
        assert!(matches(&marked, &other).is_err());
        let other = format!("{real} ");
        assert!(matches(&marked, &other).is_err());
    }

    #[test]
    fn words_are_four_decimal_elements() {
        assert!(words("1,2,3").is_err());
        assert!(words("1,2,3,x").is_err());
        assert_eq!(words(" 1, 2,3 ,4").unwrap(), ["1", "2", "3", "4"]);
    }
}
