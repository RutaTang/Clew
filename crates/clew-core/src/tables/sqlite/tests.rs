use super::*;

/// A database a SQLite of its own wrote (`tests/fixtures/sqlite`).
fn database(name: &str) -> Database {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/sqlite")
        .join(name);
    read(std::fs::File::open(&path).unwrap(), Some(&path)).expect(name)
}

fn row(table: &Table, row: usize) -> Vec<&str> {
    let columns = 0..table.column_count();
    columns.map(|column| table.cell(row, column).text).collect()
}

#[test]
fn every_kind_of_table_is_read() {
    let database = database("shop.db");
    let names: Vec<&str> = database.tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Empty", "orders", "tags", "users"]);
    let [empty, orders, tags, users] = &database.tables[..] else {
        panic!()
    };
    assert_eq!((empty.row_count(), empty.column_count()), (0, 2));
    let columns: Vec<(&str, &str)> = users
        .columns
        .iter()
        .map(|column| (column.name.as_str(), column.of.as_str()))
        .collect();
    assert_eq!(
        columns,
        [
            ("id", "integer"),
            ("name", "text"),
            ("email", "varchar(80)"),
            ("score", "real"),
            ("photo", "blob"),
            ("added", "integer"),
        ]
    );
    assert_eq!(users.row_count(), 4);
    // A row on pages of its own, and one past what a column was added to.
    let long = "x".repeat(2000);
    let photo = format!(
        "x'{}…'",
        (0..32).map(|n| format!("{n:02x}")).collect::<String>()
    );
    assert_eq!(
        row(users, 0),
        ["-7", &long, "long@x.org", "1e-9", &photo, ""]
    );
    assert_eq!(
        row(users, 1),
        ["1", "Ann", "ann@x.org", "1.5", "x'0001ff'", ""]
    );
    assert_eq!(row(users, 2), ["2", "Bjørn 雪", "", "-2.0", "", ""]);
    assert_eq!(users.cell(2, 2).kind, CellKind::Null);
    assert_eq!(users.cell(3, 2).kind, CellKind::Text);
    assert_eq!(
        row(users, 3),
        ["9223372036854775807", "last", "", "3e20", "x''", ""]
    );
    // Worked out when asked for: not in the file. Kept: in it.
    assert_eq!(orders.row_count(), 300);
    assert_eq!(row(orders, 5), ["6", "2", "nnnnn", "", "10", "2024-01-06"]);
    // One that is its key's index, in its key's order.
    assert_eq!(tags.row_count(), 200);
    assert_eq!(row(tags, 0), ["w0", "0", "0.0"]);
    assert_eq!(row(tags, 199), ["w4", "39", "99.5"]);
    assert!(database.tables.iter().all(|table| table.whole));
    let map = database.map.unwrap();
    let cards: Vec<&str> = map.nodes.iter().map(|node| node.label.as_str()).collect();
    assert_eq!(cards, ["Empty", "orders", "tags", "users", "totals"]);
    assert_eq!((map.edges[0].from, map.edges[0].to), (1, 3));
}

#[test]
fn wide_text_is_read_as_what_it_says() {
    let database = database("wide.db");
    let users = &database.tables[3];
    assert_eq!(users.cell(2, 1).text, "Bjørn 雪");
    assert_eq!(users.columns[1].name, "name");
    assert_eq!(database.tables[1].row_count(), 5);
}

#[test]
fn what_is_only_in_the_log_is_read() {
    let database = database("live.db");
    let table = &database.tables[0];
    assert_eq!(table.row_count(), 2);
    assert_eq!(row(table, 0), ["1", "new"]);
    assert_eq!(row(table, 1), ["2", "two"]);
}

#[test]
fn a_log_is_read_as_far_as_it_was_finished() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sqlite");
    let file = std::fs::read(folder.join("live.db")).unwrap();
    let log = std::fs::read(folder.join("live.db-wal")).unwrap();
    let rows = |log: Vec<u8>| {
        let cursor = |bytes: Vec<u8>| std::io::Cursor::new(bytes);
        let log: Log = Box::new(cursor(log));
        let database = read_from(cursor(file.clone()), Some(log)).unwrap();
        database.tables[0].row_count()
    };
    assert_eq!(rows(log.clone()), 2);
    // Cut in the middle of the change, or one byte of it another.
    assert_eq!(rows(log[..log.len() - 10].to_vec()), 1);
    let mut broken = log.clone();
    let last = broken.len() - 1;
    broken[last] ^= 1;
    assert_eq!(rows(broken), 1);
    assert_eq!(rows(Vec::new()), 1);
}

#[test]
fn a_broken_file_ends_and_never_panics() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sqlite");
    let file = std::fs::read(folder.join("shop.db")).unwrap();
    let read = |bytes: Vec<u8>| read_from(std::io::Cursor::new(bytes), None);
    for end in (0..file.len()).step_by(977) {
        read(file[..end].to_vec());
    }
    // Every byte of the first pages another, a few at a time.
    let mut chance = 7u32;
    for _ in 0..400 {
        let mut bytes = file.clone();
        for _ in 0..8 {
            chance = chance.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let at = 16 + (chance >> 8) as usize % (bytes.len() - 16);
            bytes[at] = chance as u8;
        }
        read(bytes);
    }
}

/// Every table of a database, as lines: compared with what SQLite itself
/// says of it. `CLEW_TEST_SQLITE` names the file.
#[test]
#[ignore = "by hand: reads the database CLEW_TEST_SQLITE names"]
fn by_hand_dump_a_database() {
    let path = std::env::var("CLEW_TEST_SQLITE").unwrap();
    let path = Path::new(&path);
    let started = std::time::Instant::now();
    let Some(database) = read(std::fs::File::open(path).unwrap(), Some(path)) else {
        println!("@none");
        return;
    };
    eprintln!("{:?}", started.elapsed());
    for table in &database.tables {
        println!(
            "@{}\t{}\t{}\t{:?}",
            table.name,
            table.row_count(),
            table.whole,
            table.total
        );
        let columns: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        println!("#{}", serde_json::to_string(&columns).unwrap());
        for row in 0..table.row_count() {
            let cells: Vec<(String, String)> = (0..table.column_count())
                .map(|column| table.cell(row, column))
                .map(|cell| (format!("{:?}", cell.kind), cell.text.to_string()))
                .collect();
            println!("{}", serde_json::to_string(&cells).unwrap());
        }
    }
}
