use quote::ToTokens;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::process::{Command, ExitCode};
use syn::{Signature, Visibility, spanned::Spanned, visit::Visit};

const FILE_MAX: usize = 1000;
const FN_MAX: usize = 200;
const BASELINE: &str = "scripts/rust-length/baseline.tsv";
const ROOTS: &[&str] = &["crates", "apps", "scripts/rust-length"];

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Key = (String, String);
type Sizes = BTreeMap<Key, Vec<usize>>;

#[derive(Debug)]
struct Entry {
    name: String,
    start: usize,
    lines: usize,
}

#[derive(Default)]
struct Functions {
    scope: Vec<String>,
    entries: Vec<Entry>,
}

impl Functions {
    fn function(
        &mut self,
        signature: &Signature,
        prefix: Option<proc_macro2::Span>,
        block: &syn::Block,
    ) {
        let start = prefix.unwrap_or_else(|| signature.span()).start().line;
        let end = block.brace_token.span.close().end().line;
        self.entries.push(Entry {
            name: self.scope.join("::"),
            start,
            lines: end - start + 1,
        });
    }
}

fn prefix(visibility: &Visibility) -> Option<proc_macro2::Span> {
    match visibility {
        Visibility::Inherited => None,
        _ => Some(visibility.span()),
    }
}

impl<'ast> Visit<'ast> for Functions {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        self.scope.push(node.ident.to_string());
        syn::visit::visit_item_mod(self, node);
        self.scope.pop();
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let ty = node.self_ty.to_token_stream();
        let name = match &node.trait_ {
            Some((_, path, _)) => format!("<{ty} as {}>", path.to_token_stream()),
            None => format!("<{ty}>"),
        };
        self.scope.push(name);
        syn::visit::visit_item_impl(self, node);
        self.scope.pop();
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        self.scope.push(node.ident.to_string());
        syn::visit::visit_item_trait(self, node);
        self.scope.pop();
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.scope.push(node.sig.ident.to_string());
        self.function(&node.sig, prefix(&node.vis), &node.block);
        syn::visit::visit_item_fn(self, node);
        self.scope.pop();
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.scope.push(node.sig.ident.to_string());
        let start = prefix(&node.vis).or_else(|| node.defaultness.map(|token| token.span));
        self.function(&node.sig, start, &node.block);
        syn::visit::visit_impl_item_fn(self, node);
        self.scope.pop();
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.scope.push(node.sig.ident.to_string());
        if let Some(block) = &node.default {
            self.function(&node.sig, None, block);
        }
        syn::visit::visit_trait_item_fn(self, node);
        self.scope.pop();
    }
}

fn entries(path: &str, source: &str) -> Result<Vec<Entry>> {
    let syntax = syn::parse_file(source).map_err(|error| {
        format!(
            "{path}:{}: 无法解析 Rust 源码：{error}",
            error.span().start().line
        )
    })?;
    let mut result = Functions::default();
    result.visit_file(&syntax);
    result.entries.push(Entry {
        name: String::new(),
        start: 1,
        lines: source.lines().count(),
    });
    result
        .entries
        .sort_by_key(|entry| std::cmp::Reverse(entry.lines));
    Ok(result.entries)
}

#[derive(Clone, Copy)]
enum Snapshot<'a> {
    Worktree,
    Index,
    Commit(&'a str),
}

fn git(args: &[&str]) -> Result<String> {
    let output = Command::new("git").args(args).output()?;
    if !output.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn sources(snapshot: Snapshot<'_>) -> Result<BTreeSet<String>> {
    let args: &[&str] = match snapshot {
        Snapshot::Worktree => &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
        ],
        Snapshot::Index => &["ls-files", "-z", "--cached", "--"],
        Snapshot::Commit(revision) => &["ls-tree", "-r", "--name-only", "-z", revision, "--"],
    };
    let contents = git(&[args, ROOTS].concat())?;
    Ok(contents
        .split('\0')
        .filter(|path| {
            path.ends_with(".rs")
                && !path
                    .split('/')
                    .any(|part| matches!(part, "vendor" | "third_party" | "target"))
                && (!matches!(snapshot, Snapshot::Worktree) || std::path::Path::new(path).exists())
        })
        .map(str::to_owned)
        .collect())
}

fn read(snapshot: Snapshot<'_>, path: &str) -> Result<String> {
    match snapshot {
        Snapshot::Worktree => Ok(fs::read_to_string(path)?),
        Snapshot::Index => git(&["show", &format!(":{path}")]),
        Snapshot::Commit(revision) => git(&["show", &format!("{revision}:{path}")]),
    }
}

fn limit(name: &str) -> usize {
    if name.is_empty() { FILE_MAX } else { FN_MAX }
}

fn measured(snapshot: Snapshot<'_>, paths: &BTreeSet<String>) -> Result<Sizes> {
    let mut sizes = Sizes::new();
    for path in paths {
        for entry in entries(path, &read(snapshot, path)?)? {
            if entry.lines > limit(&entry.name) {
                sizes
                    .entry((path.clone(), entry.name))
                    .or_default()
                    .push(entry.lines);
            }
        }
    }
    Ok(sizes)
}

fn parse_baseline(source: &str) -> Result<Sizes> {
    let mut sizes = Sizes::new();
    for line in source.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('\t').collect();
        let [path, name, lines] = fields.as_slice() else {
            return Err(format!("基线行格式无效：{line}").into());
        };
        let size: usize = lines.parse()?;
        let list = sizes
            .entry((path.to_string(), name.to_string()))
            .or_default();
        if size <= limit(name) || list.last().is_some_and(|last| *last < size) {
            return Err(format!("基线行数无效：{line}").into());
        }
        list.push(size);
    }
    Ok(sizes)
}

fn allowed(sizes: &Sizes, key: &Key, occurrence: usize) -> usize {
    sizes
        .get(key)
        .and_then(|list| list.get(occurrence))
        .copied()
        .unwrap_or_else(|| limit(&key.1))
}

fn violations(
    path: &str,
    entries: Vec<Entry>,
    baseline: &Sizes,
    previous: Option<&Sizes>,
) -> Vec<String> {
    let mut occurrences = BTreeMap::new();
    let mut errors = Vec::new();
    for entry in entries {
        let key = (path.to_owned(), entry.name);
        let occurrence = occurrences.entry(key.clone()).or_insert(0);
        let fixed = limit(&key.1);
        let cap = allowed(baseline, &key, *occurrence)
            .min(previous.map_or(usize::MAX, |sizes| allowed(sizes, &key, *occurrence)));
        *occurrence += 1;
        if entry.lines > cap {
            let name = if key.1.is_empty() { "文件" } else { &key.1 };
            errors.push(format!(
                "{path}:{}: {name} {} 行，规范上限 {fixed} 行，当前允许 {cap} 行",
                entry.start, entry.lines
            ));
        }
    }
    errors
}

fn baseline_exists(revision: &str) -> Result<bool> {
    Ok(!git(&["ls-tree", "--name-only", revision, "--", BASELINE])?.is_empty())
}

fn run() -> Result<bool> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (snapshot, report, selected) = match args.as_slice() {
        [] => (Snapshot::Worktree, false, None),
        [arg] if arg == "--staged" => (Snapshot::Index, false, None),
        [arg] if arg == "--report-head" => (Snapshot::Commit("HEAD"), true, None),
        [arg, paths @ ..] if arg == "--paths" => (Snapshot::Worktree, false, Some(paths)),
        _ => {
            return Err("用法：bash scripts/check-rust-length.sh [--staged | --report-head | --paths 路径...]".into());
        }
    };
    let paths = sources(snapshot)?;
    if report {
        println!("# 既有超限项。列为路径、函数名（文件为空）、实际行数，使用 Tab 分隔。");
        for ((path, name), lines) in measured(snapshot, &paths)? {
            for lines in lines {
                println!("{path}\t{name}\t{lines}");
            }
        }
        return Ok(true);
    }

    let base = std::env::var("LINETO_RUST_LENGTH_BASE").unwrap_or_default();
    let mut revision = if matches!(snapshot, Snapshot::Index)
        || base.is_empty()
        || base.bytes().all(|b| b == b'0')
    {
        "HEAD".to_owned()
    } else {
        git(&[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{base}^{{commit}}"),
        ])?
        .trim()
        .to_owned()
    };
    // A first push can include commits predating adoption. Validate those
    // exceptions against the parent of the commit that introduced the baseline.
    if revision != "HEAD" && !baseline_exists(&revision)? {
        let adoption = git(&[
            "log",
            "-1",
            "--diff-filter=A",
            "--format=%H",
            "--",
            BASELINE,
        ])?;
        if !adoption.trim().is_empty() {
            revision = format!("{}^", adoption.trim());
        }
    }
    let reference = Snapshot::Commit(&revision);
    let baseline = parse_baseline(&read(snapshot, BASELINE)?)?;
    // Only baseline paths can exceed a limit. Recheck their committed lengths to
    // prevent a shortened function or file from growing back to its original size.
    let head_paths = sources(reference)?;
    let previous_paths = baseline
        .keys()
        .map(|key| key.0.clone())
        .filter(|path| head_paths.contains(path))
        .collect();
    let previous = measured(reference, &previous_paths)?;
    let old_baseline = if baseline_exists(&revision)? {
        Some(parse_baseline(&read(reference, BASELINE)?)?)
    } else {
        None
    };
    let mut errors = Vec::new();
    for (key, sizes) in &baseline {
        // On initial adoption, verify every exception against committed source.
        let ceiling = old_baseline.as_ref().unwrap_or(&previous);
        for (occurrence, &lines) in sizes.iter().enumerate() {
            let cap = allowed(ceiling, key, occurrence);
            if lines > cap {
                errors.push(format!(
                    "{BASELINE}: 不得新增或扩大豁免 {} {} {lines} > {cap}",
                    key.0, key.1
                ));
            }
        }
    }
    let mut checked = 0;
    for path in &paths {
        if selected.is_some_and(|paths| !paths.contains(path)) {
            continue;
        }
        checked += 1;
        errors.extend(violations(
            path,
            entries(path, &read(snapshot, path)?)?,
            &baseline,
            Some(&previous),
        ));
    }
    for error in &errors {
        eprintln!("{error}");
    }
    if errors.is_empty() {
        println!(
            "Rust 行数检查通过（{} 个文件，{} 条存量记录）",
            checked,
            baseline.values().map(Vec::len).sum::<usize>()
        );
    }
    Ok(errors.is_empty())
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Rust 行数检查未完成：{error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_limits_and_one_more_line() -> Result<()> {
        let source = |file_lines: usize, function_lines: usize| {
            format!(
                "fn sample() {{\n{}}}\n{}",
                "\n".repeat(function_lines - 2),
                "\n".repeat(file_lines - function_lines)
            )
        };
        for (file, function, errors) in [
            (1000, 200, 0),
            (1001, 200, 1),
            (1000, 201, 1),
            (1001, 201, 2),
        ] {
            let path = "sample.rs";
            assert_eq!(
                violations(
                    path,
                    entries(path, &source(file, function))?,
                    &Sizes::new(),
                    None
                )
                .len(),
                errors
            );
        }
        Ok(())
    }

    #[test]
    fn rust_syntax_and_scope() -> Result<()> {
        let source = "#[cfg(test)]\r\nmod tests {\r\ntrait T { fn declared(); fn provided() {} }\r\nimpl T for () {\r\nfn declared() { let _ = r#\"fn fake() { }\"#; }\r\n}\r\n#[test]\r\npub\r\nfn multi() {\r\n    /* fn comment() {} */\r\n    fn nested() {}\r\n}\r\n}";
        let entries = entries("syntax.rs", source)?;
        assert_eq!(entries.len(), 5);
        assert!(
            entries
                .iter()
                .any(|e| e.name == "tests::multi" && e.start == 8 && e.lines == 5)
        );
        assert!(entries.iter().any(|e| e.name == "tests::multi::nested"));
        assert!(
            entries
                .iter()
                .any(|e| e.name == "tests::<() as T>::declared")
        );
        assert!(entries.iter().any(|e| e.name == "tests::T::provided"));
        Ok(())
    }

    #[test]
    fn existing_debt_cannot_grow_or_transfer() -> Result<()> {
        let baseline = parse_baseline("old.rs\tf\t220\nold.rs\tf\t215\n")?;
        let head = parse_baseline("old.rs\tf\t216\nold.rs\tf\t201\n")?;
        let entries = |lengths: &[usize]| {
            lengths
                .iter()
                .map(|&lines| Entry {
                    name: "f".into(),
                    start: 1,
                    lines,
                })
                .collect()
        };
        assert!(violations("old.rs", entries(&[216, 201]), &baseline, Some(&head)).is_empty());
        assert_eq!(
            violations("old.rs", entries(&[217, 202, 201]), &baseline, Some(&head)).len(),
            3
        );
        assert_eq!(
            violations("new.rs", entries(&[216]), &baseline, Some(&head)).len(),
            1
        );
        Ok(())
    }
}
