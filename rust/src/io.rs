//! Job description shared by all tools: parameters, inputs, outputs, collection manifests.
use anyhow::{anyhow, bail, Context, Result};
use indexmap::IndexMap;
use std::path::{Path, PathBuf};

#[derive(clap::Args, Debug)]
pub struct RunArgs {
    /// Galaxy tool id (short form, e.g. Filter1, filter_tabular, tp_easyjoin_tool).
    #[arg(long)]
    pub tool: String,
    /// JSON file with the step's resolved Galaxy parameters (dag.json `params`).
    #[arg(long)]
    pub params: PathBuf,
    /// Dataset input NAME=PATH (repeatable).
    #[arg(long = "in", value_name = "NAME=PATH")]
    pub inputs: Vec<String>,
    /// Collection / multiple-dataset input NAME=MANIFEST (repeatable).
    #[arg(long = "in-list", value_name = "NAME=MANIFEST")]
    pub input_lists: Vec<String>,
    /// Dataset output NAME=PATH (repeatable).
    #[arg(long = "out", value_name = "NAME=PATH")]
    pub outputs: Vec<String>,
    /// Collection output NAME=DIR (repeatable).
    #[arg(long = "out-coll", value_name = "NAME=DIR")]
    pub output_colls: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Element {
    pub identifier: String,
    pub path: PathBuf,
}

#[derive(Debug)]
pub struct Job {
    pub params: serde_json::Value,
    pub inputs: IndexMap<String, PathBuf>,
    pub input_lists: IndexMap<String, Vec<Element>>,
    pub outputs: IndexMap<String, PathBuf>,
    pub output_colls: IndexMap<String, PathBuf>,
}

fn split_kv(s: &str) -> Result<(String, String)> {
    let (k, v) = s
        .split_once('=')
        .ok_or_else(|| anyhow!("expected NAME=VALUE, got {s:?}"))?;
    Ok((k.to_string(), v.to_string()))
}

pub fn read_manifest(path: &Path) -> Result<Vec<Element>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading manifest {}", path.display()))?;
    let base = path.parent().unwrap_or(Path::new("."));
    let mut out = Vec::new();
    for line in text.split('\n').filter(|l| !l.is_empty()) {
        let (id, p) = line
            .split_once('\t')
            .ok_or_else(|| anyhow!("manifest line without TAB: {line:?}"))?;
        let p = PathBuf::from(p);
        let p = if p.is_absolute() { p } else { base.join(p) };
        out.push(Element {
            identifier: id.to_string(),
            path: p,
        });
    }
    Ok(out)
}

impl Job {
    pub fn from_args(a: &RunArgs) -> Result<Job> {
        let params: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&a.params)
                .with_context(|| format!("reading {}", a.params.display()))?,
        )?;
        let mut inputs = IndexMap::new();
        for s in &a.inputs {
            let (k, v) = split_kv(s)?;
            inputs.insert(k, PathBuf::from(v));
        }
        let mut input_lists = IndexMap::new();
        for s in &a.input_lists {
            let (k, v) = split_kv(s)?;
            input_lists.insert(k, read_manifest(Path::new(&v))?);
        }
        let mut outputs = IndexMap::new();
        for s in &a.outputs {
            let (k, v) = split_kv(s)?;
            outputs.insert(k, PathBuf::from(v));
        }
        let mut output_colls = IndexMap::new();
        for s in &a.output_colls {
            let (k, v) = split_kv(s)?;
            output_colls.insert(k, PathBuf::from(v));
        }
        Ok(Job {
            params,
            inputs,
            input_lists,
            outputs,
            output_colls,
        })
    }
    pub fn input(&self, name: &str) -> Result<&Path> {
        self.inputs
            .get(name)
            .map(|p| p.as_path())
            .ok_or_else(|| anyhow!("missing --in {name}=..."))
    }
    pub fn input_list(&self, name: &str) -> Result<&[Element]> {
        self.input_lists
            .get(name)
            .map(|v| v.as_slice())
            .ok_or_else(|| anyhow!("missing --in-list {name}=..."))
    }
    pub fn output(&self, name: &str) -> Result<&Path> {
        self.outputs
            .get(name)
            .map(|p| p.as_path())
            .ok_or_else(|| anyhow!("missing --out {name}=..."))
    }
    pub fn output_coll(&self, name: &str) -> Result<&Path> {
        self.output_colls
            .get(name)
            .map(|p| p.as_path())
            .ok_or_else(|| anyhow!("missing --out-coll {name}=..."))
    }
    /// String parameter at a `|`-separated path (e.g. "singtabop|user|mode").
    pub fn param_str(&self, path: &str) -> Result<String> {
        let v = self.param(path)?;
        Ok(match v {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Null => String::new(),
            other => other.to_string(),
        })
    }
    pub fn param(&self, path: &str) -> Result<&serde_json::Value> {
        let mut v = &self.params;
        for part in path.split('|') {
            v = match v {
                serde_json::Value::Object(m) => m
                    .get(part)
                    .ok_or_else(|| anyhow!("parameter {path:?} not found (at {part:?})"))?,
                serde_json::Value::Array(a) => a
                    .get(
                        part.parse::<usize>()
                            .with_context(|| format!("index {part:?}"))?,
                    )
                    .ok_or_else(|| anyhow!("parameter {path:?}: index out of range"))?,
                _ => bail!("parameter {path:?}: cannot descend into scalar at {part:?}"),
            };
        }
        Ok(v)
    }
}

/// Write a collection output directory: one file per element and `manifest.tsv` in order.
pub fn write_collection(dir: &Path, elements: &[(String, String, Vec<u8>)]) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut manifest = String::new();
    for (identifier, filename, bytes) in elements {
        std::fs::write(dir.join(filename), bytes)?;
        manifest.push_str(identifier);
        manifest.push('\t');
        manifest.push_str(filename);
        manifest.push('\n');
    }
    std::fs::write(dir.join("manifest.tsv"), manifest)?;
    Ok(())
}
