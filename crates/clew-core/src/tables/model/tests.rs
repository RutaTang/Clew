use std::io::Cursor;

use super::*;

/// A file a tool of its own wrote (`tests/fixtures/models`).
fn model(name: &str) -> Model {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/models");
    let bytes = std::fs::read(folder.join(name)).unwrap();
    let magic = bytes[..8].to_vec();
    read(Cursor::new(bytes), Path::new(name), &magic).expect(name)
}

fn rows(table: &Table) -> Vec<String> {
    (0..table.row_count())
        .map(|row| {
            let cells = (0..table.column_count()).map(|column| table.cell(row, column).text);
            cells.collect::<Vec<_>>().join(" | ")
        })
        .collect()
}

#[test]
fn safetensors_are_listed_as_they_stand() {
    let model = model("small.safetensors");
    assert_eq!(
        rows(&model.tables[0]),
        [
            "body.bias | I64 | 4 | 4 | 32",
            "head.weight | F32 | 2 × 3 | 6 | 24",
            "half | F16 | 5 | 5 | 10",
        ]
    );
    let details = rows(&model.tables[1]);
    assert_eq!(details[0], "Format | Safetensors");
    assert_eq!(details[1], "Parameters | 15");
    assert!(details.contains(&"made_by | a test".to_string()));
}

#[test]
fn what_pytorch_saves_is_read_and_never_run() {
    let model = model("checkpoint.pt");
    let tensors = rows(&model.tables[0]);
    assert_eq!(
        tensors[0],
        "model.conv.weight | float32 | 4 × 3 × 3 × 3 | 108 | 432"
    );
    assert!(
        tensors.contains(&"model.bn.num_batches_tracked | int64 |  | 1 | 8".to_string()),
        "{tensors:#?}"
    );
    assert!(tensors.contains(&"optimizer.state.0.step | float32 |  | 1 | 4".to_string()));
    let details = rows(&model.tables[1]);
    for said in [
        "Format | PyTorch",
        "epoch | 3",
        "lr | 0.01",
        "optimizer.name | sgd",
    ] {
        assert!(details.contains(&said.to_string()), "{details:#?}");
    }
    // A module saved whole: its tensors, by the names its own parts have.
    let whole = self::model("whole.pt");
    assert_eq!(
        rows(&whole.tables[0]),
        [
            "0.weight | float32 | 3 × 2 | 6 | 24",
            "0.bias | float32 | 3 | 3 | 12",
        ]
    );
}

#[test]
fn numpys_arrays_are_rows() {
    let model = model("grid.npy");
    assert_eq!(
        rows(&model.tables[0]),
        ["1.5 | -2 | 0.1", "3 | inf | 0.0000001"]
    );
    assert_eq!(model.tables[0].numbers, [0, 1]);
    assert_eq!(
        rows(&model.tables[1]),
        ["Format | NumPy", "Type | float32", "Shape | 2 × 3"]
    );
    let several = self::model("several.npz");
    let of = |name: &str| {
        let table = several.tables.iter().find(|table| table.name == name);
        rows(table.expect(name))
    };
    assert_eq!(of("names"), ["ann", "bjørn"]);
    assert_eq!(of("flags"), ["True", "False"]);
    assert_eq!(of("turned"), ["0 | 1 | 2", "3 | 4 | 5"]);
    assert_eq!(of("cube"), ["0 | 1", "2 | 3", "4 | 5", "6 | 7"]);
    assert_eq!(of("half"), ["0.5", "-1.25", "65504"]);
    assert_eq!(of("one"), ["7"]);
    assert_eq!(of("z"), ["1+2j", "3-4j"]);
    assert_eq!(rows(&several.tables[0]).len(), 8);
}

#[test]
fn an_onnx_graph_is_listed_and_drawn() {
    let model = model("net.onnx");
    let [steps, tensors, details] = &model.tables[..] else {
        panic!()
    };
    let steps = rows(steps);
    assert!(
        steps[0].starts_with("Conv | /conv/Conv | image, "),
        "{steps:#?}"
    );
    assert!(steps[0].contains("kernel_shape=[3, 3]"), "{steps:#?}");
    let tensors = rows(tensors);
    assert!(
        tensors.contains(&"fc.weight | float32 | 10 × 64 | 640 | 2560".to_string()),
        "{tensors:#?}"
    );
    let details = rows(details);
    for said in [
        "Format | ONNX",
        "Operator Sets | ai.onnx 17",
        "Input | image: float32 batch × 3 × 8 × 8",
        "Output | odds: float32 batch × 10",
    ] {
        assert!(details.contains(&said.to_string()), "{details:#?}");
    }
    let map = model.map.unwrap();
    assert!(map.is_well_formed());
    let first = &map.nodes[0];
    assert_eq!(
        (first.label.as_str(), first.kind.as_str()),
        ("image", "input")
    );
    assert_eq!(first.fields[0].ty, "batch × 3 × 8 × 8");
    let conv = &map.nodes[1];
    assert_eq!((conv.label.as_str(), conv.kind.as_str()), ("Conv", "op"));
    // Its own tensors are on it, by what they are to it.
    let reshape = map.nodes.iter().find(|node| node.label == "Reshape");
    assert_eq!(reshape.unwrap().fields[0].ty, "[-1, 64]");
    let last = map.nodes.last().unwrap();
    assert_eq!(
        (last.label.as_str(), last.kind.as_str()),
        ("odds", "output")
    );
    // Every card is joined to another.
    for n in 0..map.nodes.len() {
        assert!(
            map.edges.iter().any(|edge| edge.from == n || edge.to == n),
            "{}",
            map.nodes[n].label
        );
    }
}

/// A GGUF file as llama.cpp writes one.
fn gguf() -> Vec<u8> {
    let mut out = b"GGUF".to_vec();
    let text = |out: &mut Vec<u8>, said: &str| {
        out.extend((said.len() as u64).to_le_bytes());
        out.extend(said.as_bytes());
    };
    out.extend(3u32.to_le_bytes());
    out.extend(2u64.to_le_bytes());
    out.extend(4u64.to_le_bytes());
    text(&mut out, "general.name");
    out.extend(8u32.to_le_bytes());
    text(&mut out, "Tiny");
    text(&mut out, "llama.rope.freq_base");
    out.extend(6u32.to_le_bytes());
    out.extend(10000.0f32.to_le_bytes());
    text(&mut out, "tokenizer.ggml.tokens");
    out.extend(9u32.to_le_bytes());
    out.extend(8u32.to_le_bytes());
    out.extend(20u64.to_le_bytes());
    for n in 0..20 {
        text(&mut out, &format!("t{n}"));
    }
    text(&mut out, "tokenizer.ggml.scores");
    out.extend(9u32.to_le_bytes());
    out.extend(6u32.to_le_bytes());
    out.extend(2u64.to_le_bytes());
    out.extend(1.5f32.to_le_bytes());
    out.extend(2.0f32.to_le_bytes());
    for (name, sides, of) in [
        ("token_embd.weight", vec![64u64, 20], 12u32),
        ("norm", vec![64], 0),
    ] {
        text(&mut out, name);
        out.extend((sides.len() as u32).to_le_bytes());
        for side in sides {
            out.extend(side.to_le_bytes());
        }
        out.extend(of.to_le_bytes());
        out.extend(0u64.to_le_bytes());
    }
    out
}

#[test]
fn a_gguf_says_what_it_is() {
    let bytes = gguf();
    let model = read(Cursor::new(bytes.clone()), Path::new("a"), &bytes[..8]).unwrap();
    assert_eq!(
        rows(&model.tables[0]),
        [
            "token_embd.weight | Q4_K | 64 × 20 | 1280 | 720",
            "norm | F32 | 64 | 64 | 256",
        ]
    );
    let details = rows(&model.tables[1]);
    assert_eq!(details[0], "Format | GGUF 3");
    for said in [
        "general.name | Tiny",
        "llama.rope.freq_base | 10000",
        "tokenizer.ggml.scores | [1.5, 2]",
    ] {
        assert!(details.contains(&said.to_string()), "{details:#?}");
    }
    let tokens = details.last_chunk::<2>().unwrap();
    assert!(tokens[0].starts_with("tokenizer.ggml.tokens | 20 × [\"t0\", \"t1\""));
}

#[test]
fn a_broken_model_is_none_and_never_a_panic() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/models");
    let mut files: Vec<(String, Vec<u8>)> = [
        "small.safetensors",
        "checkpoint.pt",
        "grid.npy",
        "several.npz",
        "net.onnx",
    ]
    .iter()
    .map(|name| (name.to_string(), std::fs::read(folder.join(name)).unwrap()))
    .collect();
    files.push(("a.gguf".into(), gguf()));
    let mut chance = 11u32;
    let mut next = || {
        chance = chance.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (chance >> 8) as usize
    };
    for (name, bytes) in &files {
        let magic = &bytes[..8];
        for _ in 0..300 {
            let mut broken = bytes.clone();
            broken.truncate(8 + next() % (bytes.len() - 8));
            read(Cursor::new(broken), Path::new(name), magic);
            let mut broken = bytes.clone();
            for _ in 0..6 {
                // Where a file says what is in it: its first part, or, of
                // a zip, its last.
                let at = match next() % 2 {
                    0 => 8 + next() % (bytes.len() - 8).min(2000),
                    _ => bytes.len() - 1 - next() % bytes.len().min(2000),
                };
                broken[at] = next() as u8;
            }
            read(Cursor::new(broken), Path::new(name), magic);
        }
    }
}

/// What is read of a model on this machine, its file named by
/// `CLEW_TEST_MODEL`.
#[test]
#[ignore = "by hand: reads the model CLEW_TEST_MODEL names"]
fn by_hand_dump_a_model() {
    let path = std::env::var("CLEW_TEST_MODEL").unwrap();
    let started = std::time::Instant::now();
    let mut file = std::fs::File::open(&path).unwrap();
    let mut magic = [0; 8];
    file.read_exact(&mut magic).unwrap();
    file.seek(SeekFrom::Start(0)).unwrap();
    let model = read(file, Path::new(&path), &magic).expect("a model");
    eprintln!("{:?}", started.elapsed());
    for table in &model.tables {
        println!("@{} {}", table.name, table.row_count());
        for row in rows(table) {
            println!("{row}");
        }
    }
    if let Some(map) = &model.map {
        println!("@map {} {}", map.nodes.len(), map.edges.len());
    }
}
