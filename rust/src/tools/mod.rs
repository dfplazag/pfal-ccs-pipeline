//! Dispatch from Galaxy tool id to implementation. Owner of each module noted per line.
use crate::io::Job;
use anyhow::{bail, Result};

pub mod add_value; // owner B: addValue
pub mod bg_uniq; // owner B: bg_uniq
pub mod cat1; // owner B: cat1
pub mod collapse_dataset; // owner B: collapse_dataset
pub mod collection_column_join; // owner B: collection_column_join
pub mod column_maker; // owner A: Add_a_column1
pub mod easyjoin; // owner B: tp_easyjoin_tool
pub mod extract_dataset; // owner B: __EXTRACT_DATASET__
pub mod fasta2tab; // owner B: fasta2tab
pub mod fastq_to_fasta; // owner B: fastq_to_fasta_python
pub mod filter1; // owner A: Filter1
pub mod filter_by_fasta_ids; // owner B: filter_by_fasta_ids
pub mod filter_empty_datasets; // owner B: __FILTER_EMPTY_DATASETS__
pub mod filter_tabular; // owner B: filter_tabular
pub mod grouping1; // owner A: Grouping1
pub mod merge_cols; // owner B: mergeCols1
pub mod relabel_from_file; // owner B: __RELABEL_FROM_FILE__
pub mod sorted_uniq; // owner B: tp_sorted_uniq
pub mod split_on_column; // owner B: tp_split_on_column
pub mod tab2fasta; // owner B: tab2fasta
pub mod table_compute; // owner A: table_compute
pub mod tp_cat; // owner B: tp_cat
pub mod trimmer; // owner B: trimmer

pub const SUPPORTED: &[&str] = &[
    "Add_a_column1",
    "Filter1",
    "Grouping1",
    "__EXTRACT_DATASET__",
    "__FILTER_EMPTY_DATASETS__",
    "__RELABEL_FROM_FILE__",
    "addValue",
    "bg_uniq",
    "cat1",
    "collapse_dataset",
    "collection_column_join",
    "fasta2tab",
    "fastq_to_fasta_python",
    "filter_by_fasta_ids",
    "filter_tabular",
    "mergeCols1",
    "tab2fasta",
    "table_compute",
    "tp_cat",
    "tp_easyjoin_tool",
    "tp_sorted_uniq",
    "tp_split_on_column",
    "trimmer",
];

pub fn run(tool: &str, job: &Job) -> Result<()> {
    match tool {
        "Add_a_column1" => column_maker::run(job),
        "Filter1" => filter1::run(job),
        "Grouping1" => grouping1::run(job),
        "__EXTRACT_DATASET__" => extract_dataset::run(job),
        "__FILTER_EMPTY_DATASETS__" => filter_empty_datasets::run(job),
        "__RELABEL_FROM_FILE__" => relabel_from_file::run(job),
        "addValue" => add_value::run(job),
        "bg_uniq" => bg_uniq::run(job),
        "cat1" => cat1::run(job),
        "collapse_dataset" => collapse_dataset::run(job),
        "collection_column_join" => collection_column_join::run(job),
        "fasta2tab" => fasta2tab::run(job),
        "fastq_to_fasta_python" => fastq_to_fasta::run(job),
        "filter_by_fasta_ids" => filter_by_fasta_ids::run(job),
        "filter_tabular" => filter_tabular::run(job),
        "mergeCols1" => merge_cols::run(job),
        "tab2fasta" => tab2fasta::run(job),
        "table_compute" => table_compute::run(job),
        "tp_cat" => tp_cat::run(job),
        "tp_easyjoin_tool" => easyjoin::run(job),
        "tp_sorted_uniq" => sorted_uniq::run(job),
        "tp_split_on_column" => split_on_column::run(job),
        "trimmer" => trimmer::run(job),
        other => bail!("unsupported tool {other:?}; see `pgt tools`"),
    }
}
