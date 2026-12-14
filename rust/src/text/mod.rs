//! Shared text helpers (owner B): line handling, GNU join/sort (C locale), FASTA/FASTQ parsing.
//!
//! * [`lines`]  - line splitting as coreutils/awk/Perl (bytes, `\n`) and Python text mode
//!                (UTF-8 strict, universal newlines) see it.
//! * [`gnu`]    - GNU coreutils `sort` key extraction/comparison and `join` (C locale, byte order).
//! * [`py`]     - small Python-semantics helpers (`int()`, slicing, `str.split()`, `re`).
//! * [`galaxy`] - Galaxy parameter access and parameter sanitizers, awk/printf literal handling.
//! * [`inflate`] - gzip decompression (for `fastq_to_fasta_python` on `.gz` inputs).
pub mod galaxy;
pub mod gnu;
pub mod inflate;
pub mod lines;
pub mod py;

/// Test helpers: build a [`crate::io::Job`] over temporary files.
#[cfg(test)]
pub mod testutil {
    use crate::io::{Element, Job};
    use indexmap::IndexMap;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static N: AtomicUsize = AtomicUsize::new(0);

    /// A fresh temporary directory.
    pub fn tmpdir() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "pgt-b-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub struct JobBuilder {
        pub dir: PathBuf,
        pub job: Job,
    }

    impl JobBuilder {
        pub fn new(params: serde_json::Value) -> JobBuilder {
            JobBuilder {
                dir: tmpdir(),
                job: Job {
                    params,
                    inputs: IndexMap::new(),
                    input_lists: IndexMap::new(),
                    outputs: IndexMap::new(),
                    output_colls: IndexMap::new(),
                },
            }
        }
        pub fn input(mut self, name: &str, data: &[u8]) -> Self {
            let p = self.dir.join(format!(
                "in_{}",
                self.job.inputs.len() + self.job.input_lists.len() * 100
            ));
            std::fs::write(&p, data).unwrap();
            self.job.inputs.insert(name.to_string(), p);
            self
        }
        pub fn list(mut self, name: &str, elements: &[(&str, &[u8])]) -> Self {
            let mut v = Vec::new();
            for (k, (id, data)) in elements.iter().enumerate() {
                let p = self
                    .dir
                    .join(format!("el_{}_{k}.tabular", self.job.input_lists.len()));
                std::fs::write(&p, data).unwrap();
                v.push(Element {
                    identifier: id.to_string(),
                    path: p,
                });
            }
            self.job.input_lists.insert(name.to_string(), v);
            self
        }
        pub fn output(mut self, name: &str) -> Self {
            let p = self.dir.join(format!("out_{name}"));
            self.job.outputs.insert(name.to_string(), p);
            self
        }
        pub fn coll(mut self, name: &str) -> Self {
            let p = self.dir.join(format!("coll_{name}"));
            self.job.output_colls.insert(name.to_string(), p);
            self
        }
        pub fn read_output(&self, name: &str) -> Vec<u8> {
            std::fs::read(&self.job.outputs[name]).unwrap()
        }
        /// (identifier, bytes) of a collection output in manifest order.
        pub fn read_coll(&self, name: &str) -> Vec<(String, Vec<u8>)> {
            let d = &self.job.output_colls[name];
            let m = std::fs::read_to_string(d.join("manifest.tsv")).unwrap();
            m.split('\n')
                .filter(|l| !l.is_empty())
                .map(|l| {
                    let (id, f) = l.split_once('\t').unwrap();
                    (id.to_string(), std::fs::read(d.join(f)).unwrap())
                })
                .collect()
        }
    }
}
