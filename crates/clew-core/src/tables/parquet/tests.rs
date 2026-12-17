use super::*;

/// The same forty rows, written by pyarrow 14 with each compression, both
/// kinds of page and the encodings there are.
const FILES: [(&str, &[u8]); 8] = [
    (
        "none",
        include_bytes!("../../../tests/fixtures/parquet/none.parquet"),
    ),
    (
        "snappy",
        include_bytes!("../../../tests/fixtures/parquet/snappy.parquet"),
    ),
    (
        "gzip",
        include_bytes!("../../../tests/fixtures/parquet/gzip.parquet"),
    ),
    (
        "brotli",
        include_bytes!("../../../tests/fixtures/parquet/brotli.parquet"),
    ),
    (
        "lz4",
        include_bytes!("../../../tests/fixtures/parquet/lz4.parquet"),
    ),
    (
        "zstd",
        include_bytes!("../../../tests/fixtures/parquet/zstd.parquet"),
    ),
    (
        "deltas",
        include_bytes!("../../../tests/fixtures/parquet/deltas.parquet"),
    ),
    (
        "int96",
        include_bytes!("../../../tests/fixtures/parquet/int96.parquet"),
    ),
];

fn read_bytes(bytes: &[u8]) -> Option<Table> {
    read(&mut std::io::Cursor::new(bytes))
}

fn cells(table: &Table, row: usize) -> Vec<&str> {
    (0..table.column_count())
        .map(|column| table.cell(row, column).text)
        .collect()
}

#[test]
fn every_way_of_writing_them_is_the_same_rows() {
    let mut first: Option<Table> = None;
    for (name, bytes) in FILES {
        let mut table = read_bytes(bytes).unwrap_or_else(|| panic!("{name} is read"));
        assert_eq!((table.row_count(), table.total), (40, Some(40)), "{name}");
        assert!(table.whole, "{name}");
        // A time of 96 bits says nothing of where it is the time.
        if name == "int96" {
            assert_eq!(table.cell(0, 5).text, "2024-02-28 23:59:00.25");
            continue;
        }
        table.columns.clear();
        match &first {
            Some(first) => assert_eq!(&table, first, "{name}"),
            None => first = Some(table),
        }
    }
}

#[test]
fn a_rows_values_are_written_as_what_they_are() {
    let table = read_bytes(FILES[0].1).unwrap();
    let columns: Vec<String> = table
        .columns
        .iter()
        .map(|column| format!("{} {}", column.name, column.of))
        .collect();
    assert_eq!(
        columns,
        [
            "id int64",
            "name string",
            "price double",
            "ok boolean",
            "day date",
            "at timestamp",
            "cost decimal(20, 2)",
            "tags list<string>",
            "who struct",
            "by map<string, int32>",
        ]
    );
    assert_eq!(
        cells(&table, 11),
        [
            "1121",
            "name/02",
            "10.75",
            "false",
            "2024-04-09",
            "2024-02-29 10:59:00.25Z",
            "31.63",
            r#"["t0", null, "t2"]"#,
            r#"{"id": 11, "of": [11, 11]}"#,
            r#"{"k0": 0, "k1": 1}"#,
        ]
    );
    // None there: no text, and told from a blank one.
    assert_eq!(cells(&table, 4)[1..], [""; 9]);
    assert_eq!(table.cell(4, 1).kind, CellKind::Null);
    assert_eq!(table.cell(0, 7).text, "[]");
    let kinds = [0, 1, 3, 6, 7].map(|column| table.cell(11, column).kind);
    assert_eq!(
        kinds,
        [
            CellKind::Number,
            CellKind::Text,
            CellKind::Bool,
            CellKind::Number,
            CellKind::Nested
        ]
    );
}

/// A file cut short, or with a byte of it changed, is read as far as it
/// makes sense and no further: nothing in it is taken at its word.
#[test]
fn a_damaged_file_is_no_more_than_unreadable() {
    for (_, bytes) in FILES {
        for end in (0..bytes.len()).step_by(397) {
            let _ = read_bytes(&bytes[..end]);
        }
        let mut damaged = bytes.to_vec();
        for at in (0..bytes.len()).step_by(53) {
            for change in [0x01, 0xff] {
                damaged[at] ^= change;
                if let Some(table) = read_bytes(&damaged) {
                    assert!(table.row_count() <= super::super::MAX_CELLS);
                }
                damaged[at] ^= change;
            }
        }
    }
    assert!(read_bytes(b"").is_none());
    assert!(read_bytes(b"PAR1PAR1PAR1").is_none());
}

#[test]
fn numbers_kept_as_bytes_are_written_whole() {
    assert_eq!(decimal(&[0x00], 0), "0");
    assert_eq!(decimal(&[0xff], 2), "-0.01");
    assert_eq!(decimal(&[0x01, 0x00], 0), "256");
    assert_eq!(decimal(&[0x80, 0x00], 1), "-3276.8");
    let most = [&[0x7f][..], &[0xff; 15]].concat();
    assert_eq!(decimal(&most, 0), "170141183460469231731687303715884105727");
    assert_eq!(half(0x3c00), 1.0);
    assert_eq!(half(0xc000), -2.0);
    assert_eq!(half(0x0001), 2f32.powi(-24));
    assert!(half(0x7e00).is_nan());
}

/// Read every `.parquet` under `CLEW_PARQUET_SWEEP`, and write beside each
/// what was read of it, as JSON: to be held against what another reader
/// makes of the same file.
#[test]
#[ignore = "reads the folder CLEW_PARQUET_SWEEP names"]
fn sweep_parquet_files() {
    let folder = std::env::var_os("CLEW_PARQUET_SWEEP").expect("a folder to read");
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if !is_parquet(&path) {
            continue;
        }
        let started = std::time::Instant::now();
        let table = read(&mut std::fs::File::open(&path).unwrap());
        let took = started.elapsed();
        let Some(table) = table else {
            println!("{}: not read", path.display());
            continue;
        };
        println!(
            "{}: {} of {:?} rows, {} columns, whole: {}, {took:?}",
            path.display(),
            table.row_count(),
            table.total,
            table.column_count(),
            table.whole,
        );
        let rows: Vec<Vec<(String, String)>> = (0..table.row_count())
            .map(|row| {
                (0..table.column_count())
                    .map(|column| {
                        let cell = table.cell(row, column);
                        (format!("{:?}", cell.kind), cell.text.to_string())
                    })
                    .collect()
            })
            .collect();
        let columns: Vec<_> = table.columns.iter().map(|c| (&c.name, &c.of)).collect();
        let out = serde_json::json!({ "columns": columns, "rows": rows });
        std::fs::write(path.with_extension("read.json"), out.to_string()).unwrap();
    }
}
