//! Galaxy tool `table_compute` 1.2.4+galaxy1 (pandas 1.2.4 / numpy 1.19.2). Spec:
//! spec/text-tools/table_compute.md.
//!
//! The tool_state is rendered into the `userconfig.py` the wrapper generates (`Default` / `Data`),
//! then `table_compute.py` is followed: `Utils.readcsv` (see `numeric::pandas::read_csv`), the
//! operation, and `to_csv(sep='\t', float_format='%.<precision>f', header=out_headers_col,
//! index=out_headers_row, quoting=QUOTE_NONE unless matrixapply/multiple)`.
//!
//! Implemented operations: single-table `precision`, `select` (rangemaker + iloc), `matrixapply`
//! axis 0 with `count`/`mean`/`std`/`var`/`sum`, `fulltable` custom expressions over `table`; and the
//! multiple-table custom expression over `table1..tableN`. Anything else is refused with an error.
use crate::io::Job;
use crate::numeric::gparam;
use crate::numeric::pandas::{self, DfVal, Frame, ReadOpts, Reduction};
use crate::numeric::pyexpr;
use crate::numeric::pyparse::{py_int, PyInt};
use anyhow::{anyhow, bail, Result};

/// Read options of one table section (`singtabop` or `singtabop|tables_N`), as the userconfig renders them.
fn read_opts(job: &Job, prefix: &str, narm: bool) -> Result<ReadOpts> {
    let adv =
        |k: &str| gparam::opt_str(job, &format!("{prefix}|adv|{k}")).filter(|s| !s.is_empty());
    let crn = gparam::multi_str(job, &format!("{prefix}|col_row_names"));
    let header = match adv("header") {
        Some(h) => match py_int(&h) {
            Some(PyInt::Small(0)) => true,
            _ => bail!("table_compute: unsupported adv.header {h:?} (only row 0 is supported)"),
        },
        None => crn.contains("has_col_names"),
    };
    if let Some(sf) = adv("skipfooter") {
        if py_int(&sf) != Some(PyInt::Small(0)) {
            bail!("table_compute: unsupported adv.skipfooter {sf:?} (pandas switches to the python engine)");
        }
    }
    if let Some(n) = adv("nrows") {
        bail!("table_compute: unsupported adv.nrows {n:?}");
    }
    let skip_blank = gparam::boolean(job, &format!("{prefix}|adv|skip_blank_lines"));
    Ok(ReadOpts {
        header,
        index_col: crn.contains("has_row_names"),
        keep_default_na: narm,
        skip_blank_lines: skip_blank,
    })
}

/// `Utils.rangemaker` ("1:3,2:-2" -> [0,1,2,1,0,-1,-2]); None when it reports an error.
fn rangemaker(tab: &str) -> Result<Option<Vec<i64>>> {
    let toint = |s: &str| -> Result<i64> {
        match py_int(s) {
            Some(PyInt::Small(v)) => Ok(v as i64),
            _ => bail!("table_compute: ValueError: invalid literal for int(): {s:?}"),
        }
    };
    let mut out: Vec<i64> = Vec::new();
    let mut err = false;
    for ranges in tab.split(',') {
        let nums: Vec<&str> = ranges.split(':').collect();
        if nums.len() == 1 {
            let n = toint(nums[0])?;
            if n != 0 {
                out.push(if n < 0 { n } else { n - 1 });
            } else {
                err = true;
            }
        } else if nums.len() == 2 {
            let (l, r) = (toint(nums[0])?, toint(nums[1])?);
            if l == 0 || r == 0 {
                err = true;
            } else if l < r {
                if l > 0 {
                    out.extend(l - 1..r);
                } else if r < 0 {
                    out.extend(l..r + 1);
                } else if l < 0 && r > 0 {
                    out.extend(l..0);
                    out.extend(0..r);
                }
            } else if r < l {
                if r > 0 {
                    out.extend((r - 1..l).rev());
                } else if l < 0 {
                    out.extend((r..l + 1).rev());
                } else if r < 0 && l > 0 {
                    out.extend((r..l).rev());
                }
            } else {
                err = true;
            }
        }
        if err {
            return Ok(None);
        }
    }
    Ok(Some(out))
}

fn dedupe(v: Vec<i64>) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for x in v {
        if !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

fn as_frame(v: DfVal) -> Result<Frame> {
    match v {
        DfVal::Frame(f) => Ok(f),
        DfVal::Series(s) => Ok(s.to_frame()),
        DfVal::Scalar(_) => bail!(
            "table_compute: The operation did not generate a pd.DataFrame or pd.Series to return."
        ),
    }
}

pub fn run(job: &Job) -> Result<()> {
    let out_path = job.output("table")?;
    let precision: usize = match py_int(&job.param_str("precision")?) {
        Some(PyInt::Small(p)) if (0..=20).contains(&p) => p as usize,
        _ => bail!("table_compute: invalid precision"),
    };
    let out_opts = gparam::multi_str(job, "out_opts");
    let narm = out_opts.contains("ignore_nas");
    let out_row = out_opts.contains("output_headers_row");
    if out_opts.contains("output_headers_col") {
        bail!("table_compute: writing a header row (output_headers_col) is not supported");
    }
    let use_type = job.param_str("singtabop|use_type")?;
    let (table, quote_none) = match use_type.as_str() {
        "single" => {
            let opts = read_opts(job, "singtabop", narm)?;
            let data = pandas::read_csv(&std::fs::read(job.input("singtabop|input")?)?, &opts)?;
            let mode = job.param_str("singtabop|user|mode")?;
            match mode.as_str() {
                "precision" => (data, true),
                "select" => {
                    let keep = gparam::multi_str(job, "singtabop|user|select_keepdupe");
                    let cols_unique = keep.contains("select_cols_keepdupe");
                    let rows_unique = keep.contains("select_rows_keepdupe");
                    let cw = gparam::opt_str(job, "singtabop|user|select_cols_wanted")
                        .filter(|s| !s.is_empty());
                    let rw = gparam::opt_str(job, "singtabop|user|select_rows_wanted")
                        .filter(|s| !s.is_empty());
                    let mut cols = match cw {
                        Some(s) => rangemaker(&s)?
                            .ok_or_else(|| anyhow!("table_compute: invalid column range {s:?}"))?,
                        None => (0..data.cols.len() as i64).collect(),
                    };
                    let mut rows = match rw {
                        Some(s) => rangemaker(&s)?
                            .ok_or_else(|| anyhow!("table_compute: invalid row range {s:?}"))?,
                        None => (0..data.index.len() as i64).collect(),
                    };
                    if !cols_unique {
                        cols = dedupe(cols);
                    }
                    if !rows_unique {
                        rows = dedupe(rows);
                    }
                    (pandas::iloc(&data, &rows, &cols)?, true)
                }
                "matrixapply" => {
                    let axis = job.param_str("singtabop|user|dimension")?;
                    if axis.trim() != "0" {
                        bail!("table_compute: matrixapply along axis {axis} is not supported");
                    }
                    let op = job.param_str("singtabop|user|matrixapply_func|vector_op")?;
                    let series = match op.as_str() {
                        "count" => pandas::count(&data),
                        "mean" => pandas::reduce(&data, Reduction::Mean)?,
                        "std" => pandas::reduce(&data, Reduction::Std)?,
                        "var" => pandas::reduce(&data, Reduction::Var)?,
                        "sum" => pandas::reduce(&data, Reduction::Sum)?,
                        other => {
                            bail!("table_compute: matrixapply operation {other:?} is not supported")
                        }
                    };
                    (series.to_frame(), false)
                }
                "fulltable" => {
                    let general = job.param_str("singtabop|user|general|use")?;
                    if general != "custom" {
                        bail!("table_compute: fulltable mode {general:?} is not supported");
                    }
                    let expr = job.param_str("singtabop|user|general|fulltable_custom_expr")?;
                    let ast = pyexpr::parse_expression(expr.trim())
                        .map_err(|e| anyhow!("table_compute: invalid expression {expr:?}: {e}"))?;
                    let lookup = |n: &str| {
                        if n == "table" {
                            Some(data.clone())
                        } else {
                            None
                        }
                    };
                    (as_frame(pandas::eval_df(&ast, &lookup)?)?, true)
                }
                other => bail!("table_compute: mode {other:?} is not supported"),
            }
        }
        "multiple" => {
            let n = match gparam::opt(job, "singtabop|tables") {
                Some(serde_json::Value::Array(a)) => a.len(),
                _ => bail!("table_compute: Multiple table sets not given!"),
            };
            if n == 0 {
                bail!("table_compute: Multiple table sets not given!");
            }
            let mut tables = Vec::new();
            for i in 0..n {
                let prefix = format!("singtabop|tables_{i}");
                let opts = read_opts(job, &format!("singtabop|tables|{i}"), narm)?;
                let f = pandas::read_csv(
                    &std::fs::read(job.input(&format!("{prefix}|input"))?)?,
                    &opts,
                )?;
                tables.push((format!("table{}", i + 1), f));
            }
            let expr = job.param_str("singtabop|fulltable_custom_expr")?;
            let ast = pyexpr::parse_expression(expr.trim())
                .map_err(|e| anyhow!("table_compute: invalid expression {expr:?}: {e}"))?;
            let lookup = |name: &str| {
                tables
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, f)| f.clone())
            };
            (as_frame(pandas::eval_df(&ast, &lookup)?)?, false)
        }
        other => bail!("table_compute: No such mode! {other}"),
    };
    let bytes = pandas::to_csv(&table, out_row, precision, quote_none)?;
    std::fs::write(out_path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(
            rangemaker("1:3,2:-2").unwrap(),
            Some(vec![0, 1, 2, 1, 0, -1, -2])
        );
        assert_eq!(rangemaker("1:35").unwrap().unwrap().len(), 35);
        assert_eq!(rangemaker("3:1").unwrap(), Some(vec![2, 1, 0]));
        assert_eq!(rangemaker("-3:-1").unwrap(), Some(vec![-3, -2, -1]));
        assert_eq!(rangemaker("-1:-3").unwrap(), Some(vec![-1, -2, -3]));
        assert_eq!(rangemaker("-2:2").unwrap(), Some(vec![-2, -1, 0, 1]));
        assert_eq!(rangemaker("0").unwrap(), None);
        assert_eq!(rangemaker("2:2").unwrap(), None);
        assert_eq!(rangemaker("1:2:3").unwrap(), Some(vec![]));
        assert_eq!(rangemaker("1, 3").unwrap(), Some(vec![0, 2]));
    }

    use crate::numeric::testutil::run_tool;
    use serde_json::json;

    fn single(
        user: serde_json::Value,
        crn: serde_json::Value,
        out_opts: serde_json::Value,
        prec: &str,
        input: &str,
    ) -> (Result<()>, String) {
        let params = json!({"out_opts": out_opts, "precision": prec, "singtabop": {"use_type": "single", "__current_case__": 0,
            "col_row_names": crn, "adv": {"header": null, "nrows": null, "skipfooter": null, "skip_blank_lines": true}, "user": user}});
        let (r, o) = run_tool(
            run,
            params,
            &[("singtabop|input", input.as_bytes())],
            &["table"],
        );
        (r, String::from_utf8(o[0].clone()).unwrap())
    }

    fn apply(op: &str, input: &str) -> (Result<()>, String) {
        single(
            json!({"mode": "matrixapply", "dimension": "0", "matrixapply_func": {"vector_op": op}}),
            json!(["has_row_names"]),
            json!(null),
            "20",
            input,
        )
    }

    fn multiple(t1: &str, t2: &str) -> (Result<()>, String) {
        let tab = |i: usize| json!({"__index__": i, "adv": {"header": null, "nrows": null, "skip_blank_lines": true, "skipfooter": null}, "col_row_names": null, "input": "<connected>"});
        let params = json!({"out_opts": null, "precision": "20", "singtabop": {"__current_case__": 1, "fulltable_custom_expr": "table1 + (table2 * 2)",
            "tables": [tab(0), tab(1)], "use_type": "multiple"}});
        let (r, o) = run_tool(
            run,
            params,
            &[
                ("singtabop|tables_0|input", t1.as_bytes()),
                ("singtabop|tables_1|input", t2.as_bytes()),
            ],
            &["table"],
        );
        (r, String::from_utf8(o[0].clone()).unwrap())
    }

    #[test]
    fn negative_controls() {
        let ctl = "H2O_1\t113\nH2O_2\t2\nH2O_3\t5\nH2O_4\t40\nH2O_5\t1\nH2O_6\t50\nH2O_7\t12\nH2O_8\t114\n";
        let mean = apply("mean", ctl);
        let sd = apply("std", ctl);
        assert_eq!(mean.1, "42.12500000000000000000\n");
        let thr = multiple(&mean.1, &sd.1);
        // threshold = mean + 2*SD from the re-read %.20f values (precise_xstrtod)
        let m = crate::numeric::pandas::precise_xstrtod(mean.1.trim().as_bytes()).0;
        let s = crate::numeric::pandas::precise_xstrtod(sd.1.trim().as_bytes()).0;
        assert_eq!(thr.1, format!("{:.20}\n", m + s * 2.0));
        // a single control: NaN SD written as "" and the threshold job fails (float + str)
        let one = apply("std", "H2O_1\t40\n");
        assert_eq!(one.1, "\"\"\n");
        assert!(multiple("40.00000000000000000000\n", &one.1).0.is_err());
        // no control at all: EmptyDataError
        assert!(apply("mean", "").0.is_err());
    }

    #[test]
    fn normalisation_and_counts() {
        let norm = json!({"mode": "fulltable", "general": {"use": "custom", "fulltable_custom_expr": "table / table.sum(0)"}});
        let r = single(
            norm,
            json!(["has_row_names"]),
            json!(["output_headers_row"]),
            "10",
            "seqA\t3\nseqB\t1\n",
        );
        assert_eq!(r.1, "seqA\t0.7500000000\nseqB\t0.2500000000\n");
        let cnt = json!({"mode": "matrixapply", "dimension": "0", "matrixapply_func": {"vector_op": "count"}});
        let r = single(
            cnt,
            json!(["has_col_names", "has_row_names"]),
            json!(["ignore_nas", "output_headers_row"]),
            "6",
            "#KEY\tS1\tS2 \tS3\nv1\t1\t\tNA\nv2\t\t\t2\n",
        );
        assert_eq!(r.1, "S1\t1\nS2\t0\nS3\t1\n");
    }

    #[test]
    fn select_columns() {
        let sel = json!({"mode": "select", "select_cols_wanted": "1:3", "select_keepdupe": ["select_cols_keepdupe", "select_rows_keepdupe"], "select_rows_wanted": ""});
        let r = single(
            sel.clone(),
            json!(null),
            json!(null),
            "6",
            "a\t98.765\t1e-150\t0\nb\t100.000\t60.0\t0\n",
        );
        assert_eq!(r.1, "a\t98.765000\t0.000000\nb\t100.000000\t60.000000\n");
        // fewer columns than requested: positional indexers are out-of-bounds
        assert!(single(sel, json!(null), json!(null), "6", "a\t1\n")
            .0
            .is_err());
    }
}
