//! ONNX: a protobuf of a graph — what goes in, what is done to it, what
//! comes out, and the tensors it was trained to. Read field by field, the
//! tensors' numbers stepped over.

use std::collections::HashMap;
use std::io::{Read, Seek};

use clew_protocol::{MapEdge, MapField, MapNode, ProjectMap};

use super::{
    CellKind, MAX_ROWS, Model, Reader, Table, Tensor, bits_of, details_table, shape_of, summary,
    tensors_table,
};

/// A graph of more than this many steps is listed and not drawn.
const MAX_DRAWN: usize = 3000;
const MAX_TEXT: usize = 1 << 20;
/// How many of a step's settings its card has.
const MAX_FIELDS: usize = 12;

/// A field of a message: a number, or the place of what is in it.
enum Field {
    Int(u64),
    Float(f32),
    /// Up to where it goes in the file, from where the reader is.
    Held(u64),
}

struct Wire<R>(Reader<R>);

impl<R: Read + Seek> Wire<R> {
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for n in 0..10 {
            let [byte] = self.0.array()?;
            value |= u64::from(byte & 0x7f) << (7 * n);
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    /// The next field of the message that goes to `end`: `Some(None)` at
    /// its end.
    fn field(&mut self, end: u64) -> Option<Option<(u64, Field)>> {
        if self.0.at >= end {
            return Some(None);
        }
        let tag = self.varint()?;
        let field = match tag & 7 {
            0 => Field::Int(self.varint()?),
            1 => {
                self.0.array::<8>()?;
                Field::Int(0)
            }
            2 => {
                let length = self.varint()?;
                let to = self.0.at.checked_add(length)?;
                if to > end {
                    return None;
                }
                Field::Held(to)
            }
            5 => Field::Float(f32::from_le_bytes(self.0.array()?)),
            _ => return None,
        };
        Some(Some((tag >> 3, field)))
    }

    fn text(&mut self, to: u64) -> Option<String> {
        let length = to - self.0.at;
        let bytes = self.0.bytes(length.min(MAX_TEXT as u64), MAX_TEXT)?;
        self.skip(to)?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn skip(&mut self, to: u64) -> Option<()> {
        let left = to.checked_sub(self.0.at)?;
        self.0.skip(left)
    }

    /// Numbers, one a field or all in one.
    fn ints(&mut self, field: Field, out: &mut Vec<i64>) -> Option<()> {
        match field {
            Field::Int(int) => out.push(int as i64),
            Field::Held(to) => {
                while self.0.at < to && out.len() < 1 << 16 {
                    out.push(self.varint()? as i64);
                }
                self.skip(to)?;
            }
            Field::Float(_) => {}
        }
        Some(())
    }
}

fn type_name(of: u64) -> String {
    const NAMES: [&str; 24] = [
        "undefined",
        "float32",
        "uint8",
        "int8",
        "uint16",
        "int16",
        "int32",
        "int64",
        "string",
        "bool",
        "float16",
        "float64",
        "uint32",
        "uint64",
        "complex64",
        "complex128",
        "bfloat16",
        "float8e4m3fn",
        "float8e4m3fnuz",
        "float8e5m2",
        "float8e5m2fnuz",
        "uint4",
        "int4",
        "float4e2m1",
    ];
    let name = usize::try_from(of).ok().and_then(|of| NAMES.get(of));
    name.map_or_else(|| of.to_string(), |name| name.to_string())
}

/// What goes in or comes out: its name, type and shape, a side by its name
/// where that is all that is known of it.
#[derive(Debug, Default)]
struct Port {
    name: String,
    of: String,
    shape: Vec<String>,
}

/// A step of the graph.
#[derive(Debug, Default)]
struct Step {
    name: String,
    of: String,
    domain: String,
    takes: Vec<String>,
    gives: Vec<String>,
    settings: Vec<(String, String)>,
    /// What a step that only gives a number gives.
    number: Option<Constant>,
}

/// A tensor the file has, and what it says where it is a few numbers.
#[derive(Debug, Default, Clone)]
struct Constant {
    tensor: Tensor,
    few: Option<String>,
}

#[derive(Debug, Default)]
struct Graph {
    name: String,
    steps: Vec<Step>,
    constants: Vec<Constant>,
    takes: Vec<Port>,
    gives: Vec<Port>,
}

impl<R: Read + Seek> Wire<R> {
    fn tensor(&mut self, end: u64) -> Option<Constant> {
        let mut sides = Vec::new();
        let mut constant = Constant::default();
        let mut of = 0;
        let mut raw: Option<Vec<u8>> = None;
        let mut whole = Vec::new();
        let mut floats: Vec<f32> = Vec::new();
        while let Some((number, field)) = self.field(end)? {
            match (number, field) {
                (1, field) => self.ints(field, &mut sides)?,
                (2, Field::Int(int)) => of = int,
                (4, Field::Float(float)) => floats.push(float),
                (4, Field::Held(to)) if to - self.0.at <= 64 => {
                    while self.0.at < to {
                        floats.push(f32::from_le_bytes(self.0.array()?));
                    }
                }
                (5 | 7, Field::Held(to)) if to - self.0.at <= 64 => {
                    self.ints(Field::Held(to), &mut whole)?;
                }
                (5 | 7, Field::Int(int)) => whole.push(int as i64),
                (8, Field::Held(to)) => constant.tensor.name = self.text(to)?,
                (9, Field::Held(to)) if to - self.0.at <= 64 => {
                    raw = Some(self.0.bytes(to - self.0.at, 64)?);
                }
                (_, Field::Held(to)) => self.skip(to)?,
                _ => {}
            }
        }
        let tensor = &mut constant.tensor;
        tensor.of = type_name(of);
        tensor.shape = sides.iter().map(|&side| side.max(0) as u64).collect();
        let bits = bits_of(&tensor.of);
        tensor.bytes = bits.and_then(|bits| tensor.numbers().checked_mul(bits)?.checked_div(8));
        if tensor.numbers() <= 8 {
            let said: Vec<String> = match (of, raw) {
                (1, Some(raw)) => raw
                    .chunks_exact(4)
                    .filter_map(|four| Some(f32::from_le_bytes(four.try_into().ok()?).to_string()))
                    .collect(),
                (7, Some(raw)) => raw
                    .chunks_exact(8)
                    .filter_map(|four| Some(i64::from_le_bytes(four.try_into().ok()?).to_string()))
                    .collect(),
                (1, None) => floats.iter().map(f32::to_string).collect(),
                (_, None) => whole.iter().map(i64::to_string).collect(),
                _ => Vec::new(),
            };
            if said.len() as u64 == tensor.numbers() && !said.is_empty() {
                constant.few = Some(match tensor.shape.is_empty() {
                    true => said.join(", "),
                    false => format!("[{}]", said.join(", ")),
                });
            }
        }
        Some(constant)
    }

    fn port(&mut self, end: u64) -> Option<Port> {
        let mut port = Port::default();
        while let Some((number, field)) = self.field(end)? {
            match (number, field) {
                (1, Field::Held(to)) => port.name = self.text(to)?,
                (2, Field::Held(to)) => {
                    // A type: a tensor's, of one type and a shape.
                    while let Some((number, field)) = self.field(to)? {
                        match (number, field) {
                            (1 | 8, Field::Held(to)) => self.port_type(to, &mut port)?,
                            (_, Field::Held(to)) => self.skip(to)?,
                            _ => {}
                        }
                    }
                }
                (_, Field::Held(to)) => self.skip(to)?,
                _ => {}
            }
        }
        Some(port)
    }

    fn port_type(&mut self, end: u64, port: &mut Port) -> Option<()> {
        while let Some((number, field)) = self.field(end)? {
            match (number, field) {
                (1, Field::Int(of)) => port.of = type_name(of),
                (2, Field::Held(to)) => {
                    while let Some((_, field)) = self.field(to)? {
                        let Field::Held(to) = field else { continue };
                        let mut side = "?".to_string();
                        while let Some((number, field)) = self.field(to)? {
                            match (number, field) {
                                (1, Field::Int(long)) => side = long.to_string(),
                                (2, Field::Held(to)) => side = self.text(to)?,
                                (_, Field::Held(to)) => self.skip(to)?,
                                _ => {}
                            }
                        }
                        port.shape.push(side);
                    }
                }
                (_, Field::Held(to)) => self.skip(to)?,
                _ => {}
            }
        }
        Some(())
    }

    /// A setting of a step: its name, and what it is set to.
    fn setting(&mut self, end: u64, step: &mut Step) -> Option<()> {
        let mut name = String::new();
        let mut said = String::new();
        let mut ints = Vec::new();
        let mut floats: Vec<String> = Vec::new();
        let mut texts = Vec::new();
        let mut of = 0;
        while let Some((number, field)) = self.field(end)? {
            match (number, field) {
                (1, Field::Held(to)) => name = self.text(to)?,
                (2, Field::Float(float)) => said = float.to_string(),
                (3, Field::Int(int)) => said = (int as i64).to_string(),
                (4, Field::Held(to)) => said = self.text(to)?,
                (5, Field::Held(to)) => {
                    let constant = self.tensor(to)?;
                    said = match &constant.few {
                        Some(few) => few.clone(),
                        None => {
                            let shape = shape_of(&constant.tensor.shape);
                            format!("{} {shape}", constant.tensor.of)
                        }
                    };
                    step.number = Some(constant);
                }
                (6, Field::Held(to)) => {
                    self.skip(to)?;
                    said = "graph".into();
                }
                (7, Field::Float(float)) => floats.push(float.to_string()),
                (7, Field::Held(to)) => {
                    while self.0.at < to && floats.len() < 64 {
                        floats.push(f32::from_le_bytes(self.0.array()?).to_string());
                    }
                    self.skip(to)?;
                }
                (8, field) => self.ints(field, &mut ints)?,
                (9, Field::Held(to)) => texts.push(self.text(to)?),
                (20, Field::Int(int)) => of = int,
                (_, Field::Held(to)) => self.skip(to)?,
                _ => {}
            }
        }
        match of {
            6 => said = format!("[{}]", floats.join(", ")),
            7 => {
                let ints: Vec<String> = ints.iter().take(64).map(i64::to_string).collect();
                said = format!("[{}]", ints.join(", "));
            }
            8 => said = format!("[{}]", texts.join(", ")),
            _ => {}
        }
        step.settings.push((name, said));
        Some(())
    }

    fn step(&mut self, end: u64) -> Option<Step> {
        let mut step = Step::default();
        while let Some((number, field)) = self.field(end)? {
            let Field::Held(to) = field else { continue };
            match number {
                1 => step.takes.push(self.text(to)?),
                2 => step.gives.push(self.text(to)?),
                3 => step.name = self.text(to)?,
                4 => step.of = self.text(to)?,
                5 => self.setting(to, &mut step)?,
                7 => step.domain = self.text(to)?,
                _ => self.skip(to)?,
            }
        }
        Some(step)
    }

    fn graph(&mut self, end: u64) -> Option<Graph> {
        let mut graph = Graph::default();
        while let Some((number, field)) = self.field(end)? {
            let Field::Held(to) = field else { continue };
            let full = graph.steps.len() >= MAX_ROWS || graph.constants.len() >= MAX_ROWS;
            match number {
                _ if full => self.skip(to)?,
                1 => graph.steps.push(self.step(to)?),
                2 => graph.name = self.text(to)?,
                5 => graph.constants.push(self.tensor(to)?),
                11 => graph.takes.push(self.port(to)?),
                12 => graph.gives.push(self.port(to)?),
                _ => self.skip(to)?,
            }
        }
        Some(graph)
    }
}

pub fn read(file: impl Read + Seek) -> Option<Model> {
    let reader = Reader::new(file)?;
    let end = reader.end;
    let mut wire = Wire(reader);
    let mut details = vec![("Format".to_string(), "ONNX".to_string())];
    let mut told = Vec::new();
    let mut sets: Vec<String> = Vec::new();
    let mut graph = None;
    let mut producer = String::new();
    while let Some((number, field)) = wire.field(end)? {
        match (number, field) {
            (1, Field::Int(version)) => {
                details.push(("IR Version".into(), version.to_string()));
            }
            (2, Field::Held(to)) => producer = wire.text(to)?,
            (3, Field::Held(to)) => {
                let version = wire.text(to)?;
                producer = format!("{producer} {version}").trim().to_string();
            }
            (4, Field::Held(to)) => told.push(("Domain".to_string(), wire.text(to)?)),
            (5, Field::Int(version)) => {
                told.push(("Version".into(), version.to_string()));
            }
            (6, Field::Held(to)) => told.push(("Description".into(), wire.text(to)?)),
            (7, Field::Held(to)) => graph = Some(wire.graph(to)?),
            (8, Field::Held(to)) => {
                let (mut domain, mut version) = (String::new(), 0);
                while let Some((number, field)) = wire.field(to)? {
                    match (number, field) {
                        (1, Field::Held(to)) => domain = wire.text(to)?,
                        (2, Field::Int(int)) => version = int,
                        (_, Field::Held(to)) => wire.skip(to)?,
                        _ => {}
                    }
                }
                let domain = if domain.is_empty() {
                    "ai.onnx"
                } else {
                    &domain
                };
                sets.push(format!("{domain} {version}"));
            }
            (14, Field::Held(to)) => {
                let (mut name, mut value) = (String::new(), String::new());
                while let Some((number, field)) = wire.field(to)? {
                    match (number, field) {
                        (1, Field::Held(to)) => name = wire.text(to)?,
                        (2, Field::Held(to)) => value = wire.text(to)?,
                        (_, Field::Held(to)) => wire.skip(to)?,
                        _ => {}
                    }
                }
                told.push((name, value));
            }
            (_, Field::Held(to)) => wire.skip(to)?,
            _ => {}
        }
    }
    let graph = graph?;
    if !producer.is_empty() {
        details.push(("Producer".into(), producer));
    }
    if !sets.is_empty() {
        details.push(("Operator Sets".into(), sets.join(", ")));
    }
    let tensors: Vec<Tensor> = graph.constants.iter().map(|c| c.tensor.clone()).collect();
    details.extend(summary(&tensors));
    details.push(("Nodes".into(), graph.steps.len().to_string()));
    let is_constant: std::collections::HashSet<&str> =
        tensors.iter().map(|tensor| tensor.name.as_str()).collect();
    let port = |what: &str, port: &Port| {
        let shape = port.shape.join(" × ");
        (
            what.to_string(),
            format!("{}: {} {shape}", port.name, port.of)
                .trim_end()
                .to_string(),
        )
    };
    let takes = graph.takes.iter();
    let takes = takes.filter(|p| !is_constant.contains(p.name.as_str()));
    details.extend(takes.map(|p| port("Input", p)));
    details.extend(graph.gives.iter().map(|p| port("Output", p)));
    details.extend(told.into_iter().filter(|(_, said)| !said.is_empty()));
    let map = drawn(&graph);
    Some(Model {
        tables: vec![
            steps_table(&graph.steps),
            tensors_table(&tensors),
            details_table(&details),
        ],
        map,
    })
}

fn steps_table(steps: &[Step]) -> Table {
    let columns = ["Operator", "Name", "Inputs", "Outputs", "Attributes"];
    let mut table = Table::of_columns("Nodes", &columns);
    for step in steps {
        table.push(&step.of, CellKind::Text);
        table.push(&step.name, CellKind::Text);
        table.push(&step.takes.join(", "), CellKind::Text);
        table.push(&step.gives.join(", "), CellKind::Text);
        let settings = step.settings.iter().map(|(name, said)| {
            let short: String = said.chars().take(200).collect();
            format!("{name}={short}")
        });
        table.push(&settings.collect::<Vec<_>>().join(", "), CellKind::Text);
        table.end_row();
    }
    table
}

/// The end of a tensor's name, which says what it is to its step:
/// `weight`.
fn tail(name: &str) -> &str {
    let end = name.rsplit(['/', '.', ':']).find(|part| !part.is_empty());
    end.unwrap_or(name)
}

/// The graph as cards joined by arrows, from what goes in to what comes
/// out: the tensors a step has of its own are on its card.
fn drawn(graph: &Graph) -> Option<ProjectMap> {
    let steps: Vec<(usize, &Step)> = (graph.steps.iter().enumerate())
        .filter(|(_, step)| step.of != "Constant")
        .collect();
    if steps.is_empty() || steps.len() > MAX_DRAWN {
        return None;
    }
    let mut constants: HashMap<&str, &Constant> = HashMap::new();
    for constant in &graph.constants {
        constants.insert(&constant.tensor.name, constant);
    }
    // A step that only gives a number is that number.
    let mut numbers: HashMap<&str, &Step> = HashMap::new();
    for step in graph.steps.iter().filter(|step| step.of == "Constant") {
        numbers.extend(step.gives.iter().map(|name| (name.as_str(), step)));
    }
    let mut map = ProjectMap {
        id: "flow.model".into(),
        title: graph.name.clone(),
        ..ProjectMap::default()
    };
    // What gives each tensor.
    let mut from: HashMap<&str, usize> = HashMap::new();
    let node = |label: &str, kind: &str, detail: &str, fields: Vec<MapField>| MapNode {
        label: label.to_string(),
        kind: kind.to_string(),
        detail: detail.to_string(),
        fields,
        ..MapNode::default()
    };
    let field = |name: &str, said: &str| MapField {
        name: name.to_string(),
        ty: said.chars().take(120).collect(),
        ..MapField::default()
    };
    let port = |port: &Port, kind: &str| {
        let shape = port.shape.join(" × ");
        node(&port.name, kind, "", vec![field(&port.of, &shape)])
    };
    for taken in &graph.takes {
        if !constants.contains_key(taken.name.as_str()) {
            from.insert(&taken.name, map.nodes.len());
            map.nodes.push(port(taken, "input"));
        }
    }
    let first = map.nodes.len();
    for &(row, step) in &steps {
        let mut fields = Vec::new();
        for name in &step.takes {
            let held = constants.get(name.as_str()).copied();
            let held = held.or_else(|| numbers.get(name.as_str())?.number.as_ref());
            match (held, numbers.get(name.as_str())) {
                (Some(held), _) => {
                    let said = held.few.clone();
                    let said = said.unwrap_or_else(|| shape_of(&held.tensor.shape));
                    fields.push(field(tail(name), &said));
                }
                (None, Some(step)) => {
                    let said = step.settings.first().map_or("", |(_, said)| said.as_str());
                    fields.push(field(tail(name), said));
                }
                _ => {}
            }
        }
        for (name, said) in &step.settings {
            fields.push(field(name, said));
        }
        let more = fields.len().saturating_sub(MAX_FIELDS);
        if more > 1 {
            fields.truncate(MAX_FIELDS - 1);
            fields.push(field(&format!("+{}", more + 1), ""));
        }
        for given in &step.gives {
            from.insert(given, map.nodes.len());
        }
        let detail = match step.domain.is_empty() {
            true => step.name.clone(),
            false => format!("{}\n{}", step.name, step.domain),
        };
        map.nodes.push(MapNode {
            // Its row among all the steps: the line of a file it has none of.
            line: row + 1,
            ..node(&step.of, "op", detail.trim(), fields)
        });
    }
    let mut join = |tensor: &str, to: usize| {
        if let Some(&from) = from.get(tensor)
            && from != to
        {
            map.edges.push(MapEdge {
                from,
                to,
                label: tensor.to_string(),
                fields: Vec::new(),
            });
        }
    };
    for (n, (_, step)) in steps.iter().enumerate() {
        for name in &step.takes {
            join(name, first + n);
        }
    }
    let gives = first + steps.len();
    for (n, given) in graph.gives.iter().enumerate() {
        join(&given.name, gives + n);
    }
    map.nodes
        .extend(graph.gives.iter().map(|p| port(p, "output")));
    Some(map)
}
