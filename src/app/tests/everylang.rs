//! Every language's graphs: one small project per language Clew reads,
//! laid out as its own tools lay one out — an entry, a service in another
//! file, a model that extends a base and holds another type — and the
//! arrows its Call Graph, Import Graph and Type Graph must draw for it.
//!
//! Each language has a test of its own, so a run says which language a
//! graph is short for. `EVERYLANG_DUMP=1` prints what was drawn.

use super::*;
use std::collections::BTreeSet;

/// What the graphs drew of a project, in words a test can name: a call as
/// `caller -> callee`, an import as `from -> to` (project-relative files),
/// a type's relation as `A extends B` or `A uses B`.
struct Drawn {
    calls: BTreeSet<String>,
    imports: BTreeSet<String>,
    /// Imports of what is not the project's: a library's, the language's.
    external: BTreeSet<String>,
    /// Imports that resolved to nothing, `file: specifier`.
    unresolved: BTreeSet<String>,
    types: BTreeSet<String>,
    /// The ids of the project's own maps.
    maps: BTreeSet<String>,
}

/// The graphs of the project of `files`, built as the app builds them.
fn drawn(tag: &str, files: &[(&str, &str)]) -> Drawn {
    let (app, root) = calls_project(tag, files, true);
    drawn_of(tag, app, root)
}

/// The graphs of the folder `root` as it stands, read where it is: its
/// build files, its ignore rules and every file the app would list.
fn drawn_in_place(tag: &str, root: &Path) -> Drawn {
    let root = root.canonicalize().unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root.clone());
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    drawn_of(tag, app, root)
}

/// The graphs of the project `app` has open at `root`.
fn drawn_of(tag: &str, mut app: App, root: PathBuf) -> Drawn {
    let rel = |p: &Path| {
        p.strip_prefix(&root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
    };
    let listed = app.proj.project.as_ref().unwrap().files.clone();
    let opened = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
    settle_graphs(&mut app, opened);
    let graph = app.proj.project_calls.graph.clone();
    let mut calls = BTreeSet::new();
    for id in 0..graph.node_count() {
        for &to in graph.callees_of(id) {
            calls.insert(format!(
                "{} -> {}",
                graph.node(id).name,
                graph.node(to).name
            ));
        }
    }
    let (mut imports, mut external, mut unresolved) =
        (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for file in listed.iter() {
        for edge in app.proj.import_graph.imports(&file.abs) {
            match &edge.target {
                imports::Target::Internal(to) => {
                    imports.insert(format!("{} -> {}", rel(&file.abs), rel(to)));
                }
                imports::Target::External(name) => {
                    // (A sweep asks who imports a library: SWEEP_EXTERNAL.)
                    if std::env::var("SWEEP_EXTERNAL").is_ok_and(|asked| asked == *name) {
                        println!("  {name} from {} line {}", rel(&file.abs), edge.line);
                    }
                    external.insert(name.clone());
                }
                imports::Target::Unresolved(spec) => {
                    unresolved.insert(format!("{}: {spec}", rel(&file.abs)));
                }
            }
        }
    }
    let _ = app.apply_docs(super::screen_tour::api_docs(&root, &listed));
    app.proj.docs.rev = app.proj.registry.revision();
    // The Rust structure index: where `impl Trait for Type` is read from.
    app.proj.structure = structure::build(&root, &listed);
    app.proj.structure_rev += 1;
    app.rebuild_type_graph();
    let g = app.proj.type_graph.clone();
    let types = g
        .edges
        .iter()
        .map(|&(from, to, relation)| {
            let word = match relation {
                crate::typegraph::Relation::Inherits => "extends",
                crate::typegraph::Relation::Uses => "uses",
            };
            format!("{} {word} {}", g.nodes[from].name, g.nodes[to].name)
        })
        .collect();
    let maps = clew_core::maps::build(&root, &listed)
        .into_iter()
        .map(|m| m.id)
        .collect();
    let drawn = Drawn {
        calls,
        imports,
        external,
        unresolved,
        types,
        maps,
    };
    if std::env::var_os("EVERYLANG_DUMP").is_some() {
        println!("== {tag}\n{}", drawn.said());
        let at = |id: usize| {
            let node = graph.node(id);
            format!("{}@{}:{}", node.name, rel(&node.file), node.line)
        };
        for id in 0..graph.node_count() {
            for &to in graph.callees_of(id) {
                println!("  placed: {} -> {}", at(id), at(to));
            }
        }
        let nodes: Vec<String> = (0..graph.node_count())
            .map(|id| format!("{} ({})", at(id), graph.node(id).kind))
            .collect();
        println!("functions: {nodes:?}");
        let nodes: Vec<String> = g
            .nodes
            .iter()
            .map(|n| format!("{}@{}:{} ({})", n.name, n.rel, n.line, n.kind))
            .collect();
        println!("types: {nodes:?}");
    }
    drawn
}

impl Drawn {
    fn said(&self) -> String {
        let list =
            |set: &BTreeSet<String>| set.iter().map(|s| format!("    {s}\n")).collect::<String>();
        format!(
            "  calls:\n{}  imports:\n{}  external:\n{}  unresolved:\n{}  types:\n{}  maps:\n{}",
            list(&self.calls),
            list(&self.imports),
            list(&self.external),
            list(&self.unresolved),
            list(&self.types),
            list(&self.maps)
        )
    }

    /// Every arrow named is drawn, none of `never` is, and no import of
    /// the project's own files is left unresolved.
    fn has(&self, calls: &[&str], imports: &[&str], types: &[&str], never: &[&str]) {
        let mut wrong = Vec::new();
        let mut missing = |what: &str, set: &BTreeSet<String>, wanted: &[&str]| {
            for arrow in wanted {
                if !set.contains(*arrow) {
                    wrong.push(format!("no {what} {arrow}"));
                }
            }
        };
        missing("call", &self.calls, calls);
        missing("import", &self.imports, imports);
        missing("type arrow", &self.types, types);
        for arrow in never {
            if self.calls.contains(*arrow)
                || self.imports.contains(*arrow)
                || self.types.contains(*arrow)
            {
                wrong.push(format!("drawn, and not so: {arrow}"));
            }
        }
        for import in &self.unresolved {
            wrong.push(format!("unresolved import {import}"));
        }
        assert!(wrong.is_empty(), "{wrong:#?}\ndrawn:\n{}", self.said());
    }
}

#[test]
fn every_graph_of_a_rust_project() {
    let drawn = drawn(
        "everylang-rust",
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            (
                "src/main.rs",
                "mod model;\nmod pricing;\nmod store;\n\nuse crate::model::Order;\nuse store::Store;\n\nfn main() {\n    let mut store = Store::open();\n    let order = Order::new(3);\n    store.save(&order);\n    let total = pricing::total_of(&order);\n    println!(\"{total}\");\n}\n",
            ),
            (
                "src/model.rs",
                "use std::fmt;\n\npub trait Priced {\n    fn price(&self) -> u32;\n}\n\npub struct Line {\n    pub cents: u32,\n}\n\npub struct Order {\n    pub lines: Vec<Line>,\n}\n\nimpl Order {\n    pub fn new(n: u32) -> Order {\n        Order { lines: vec![Line { cents: n }] }\n    }\n}\n\nimpl Priced for Order {\n    fn price(&self) -> u32 {\n        self.lines.iter().map(|l| l.cents).sum()\n    }\n}\n\nimpl fmt::Display for Order {\n    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {\n        write!(f, \"{}\", self.price())\n    }\n}\n",
            ),
            (
                "src/pricing.rs",
                "use crate::model::{Order, Priced};\n\npub fn total_of(order: &Order) -> u32 {\n    with_tax(order.price())\n}\n\nfn with_tax(cents: u32) -> u32 {\n    cents + cents / 10\n}\n",
            ),
            (
                "src/store.rs",
                "use super::model::Order;\n\npub struct Store {\n    saved: Vec<Order>,\n}\n\nimpl Store {\n    pub fn open() -> Store {\n        Store { saved: Vec::new() }\n    }\n\n    pub fn save(&mut self, order: &Order) {\n        self.log(order);\n    }\n\n    fn log(&self, _order: &Order) {}\n}\n",
            ),
        ],
    );
    drawn.has(
        &[
            "main -> open",
            "main -> new",
            "main -> save",
            "main -> total_of",
            "total_of -> with_tax",
            "total_of -> price",
            "save -> log",
            "fmt -> price",
        ],
        &[
            "src/main.rs -> src/model.rs",
            "src/main.rs -> src/store.rs",
            "src/main.rs -> src/pricing.rs",
            "src/pricing.rs -> src/model.rs",
            "src/store.rs -> src/model.rs",
        ],
        &[
            "Order extends Priced",
            "Order uses Line",
            "Store uses Order",
        ],
        &[],
    );
}

#[test]
fn every_graph_of_a_python_project() {
    let drawn = drawn(
        "everylang-python",
        &[
            (
                "pyproject.toml",
                "[project]\nname = \"shop\"\nversion = \"0.1.0\"\n",
            ),
            ("shop/__init__.py", ""),
            (
                "shop/cli.py",
                r#"import sys

from shop import pricing
from shop.models import Line, Order
from shop.store import Store


def main() -> int:
    store = Store()
    order = Order([Line(300)])
    store.save(order)
    print(pricing.total_of(order))
    return 0


if __name__ == "__main__":
    sys.exit(main())
"#,
            ),
            (
                "shop/models.py",
                r#"from dataclasses import dataclass, field


class Priced:
    def price(self) -> int:
        raise NotImplementedError


@dataclass
class Line:
    cents: int


@dataclass
class Order(Priced):
    lines: list[Line] = field(default_factory=list)

    def price(self) -> int:
        return sum(line.cents for line in self.lines)
"#,
            ),
            (
                "shop/pricing.py",
                r#"from .models import Order


def total_of(order: Order) -> int:
    return with_tax(order.price())


def with_tax(cents: int) -> int:
    return cents + cents // 10
"#,
            ),
            (
                "shop/store.py",
                r#"from shop.models import Order


class Store:
    def __init__(self) -> None:
        self.saved: list[Order] = []

    def save(self, order: Order) -> None:
        self.log(order)
        self.saved.append(order)

    def log(self, order: Order) -> None:
        print(order.price())
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save",
            "main -> total_of",
            "total_of -> with_tax",
            "total_of -> price",
            "save -> log",
            "log -> price",
        ],
        &[
            "shop/cli.py -> shop/pricing.py",
            "shop/cli.py -> shop/models.py",
            "shop/cli.py -> shop/store.py",
            "shop/pricing.py -> shop/models.py",
            "shop/store.py -> shop/models.py",
        ],
        &[
            "Order extends Priced",
            "Order uses Line",
            "Store uses Order",
        ],
        &[],
    );
}

#[test]
fn every_graph_of_a_typescript_project() {
    let drawn = drawn(
        "everylang-typescript",
        &[
            (
                "package.json",
                "{\n  \"name\": \"shop\",\n  \"version\": \"0.1.0\",\n  \"type\": \"module\"\n}\n",
            ),
            (
                "tsconfig.json",
                "{\n  \"compilerOptions\": { \"strict\": true, \"baseUrl\": \".\", \"paths\": { \"@/*\": [\"src/*\"] } }\n}\n",
            ),
            (
                "src/index.ts",
                r#"import { Order } from "./model";
import * as pricing from "./pricing";
import { Store } from "@/store";

function main(): void {
  const store = new Store();
  const order = new Order();
  store.save(order);
  console.log(pricing.totalOf(order));
}

main();
"#,
            ),
            (
                "src/model.ts",
                r#"export interface Priced {
  price(): number;
}

export class Line {
  constructor(public cents: number) {}
}

export class Order implements Priced {
  lines: Line[] = [];

  price(): number {
    return this.lines.reduce((sum, line) => sum + line.cents, 0);
  }
}
"#,
            ),
            (
                "src/pricing.ts",
                r#"import { Order } from "./model.js";

export function totalOf(order: Order): number {
  return withTax(order.price());
}

function withTax(cents: number): number {
  return cents + Math.floor(cents / 10);
}
"#,
            ),
            (
                "src/store.ts",
                r#"import type { Order } from "./model";

export class Store {
  private saved: Order[] = [];

  save(order: Order): void {
    this.log(order);
    this.saved.push(order);
  }

  private log(order: Order): void {
    console.log(order.price());
  }
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save",
            "main -> totalOf",
            "totalOf -> withTax",
            "totalOf -> price",
            "save -> log",
            "log -> price",
        ],
        &[
            "src/index.ts -> src/model.ts",
            "src/index.ts -> src/pricing.ts",
            "src/index.ts -> src/store.ts",
            "src/pricing.ts -> src/model.ts",
            "src/store.ts -> src/model.ts",
        ],
        &[
            "Order extends Priced",
            "Order uses Line",
            "Store uses Order",
        ],
        &[],
    );
}

#[test]
fn every_graph_of_a_javascript_project() {
    let drawn = drawn(
        "everylang-javascript",
        &[
            (
                "package.json",
                "{\n  \"name\": \"shop\",\n  \"version\": \"0.1.0\",\n  \"main\": \"index.js\"\n}\n",
            ),
            (
                "index.js",
                r#"const { Order } = require("./lib/model");
const pricing = require("./lib/pricing");
const Store = require("./lib/store");

function main() {
  const store = new Store();
  const order = new Order([{ cents: 300 }]);
  store.save(order);
  console.log(pricing.totalOf(order));
}

main();
"#,
            ),
            (
                "lib/model.js",
                r#"class Priced {
  price() {
    throw new Error("not priced");
  }
}

class Order extends Priced {
  constructor(lines) {
    super();
    this.lines = lines;
  }

  price() {
    return this.lines.reduce((sum, line) => sum + line.cents, 0);
  }
}

module.exports = { Priced, Order };
"#,
            ),
            (
                "lib/pricing.js",
                r#"const withTax = (cents) => cents + Math.floor(cents / 10);

function totalOf(order) {
  return withTax(order.price());
}

module.exports = { totalOf };
"#,
            ),
            (
                "lib/store.js",
                r#"const { Order } = require("./model");

class Store {
  constructor() {
    this.saved = [];
  }

  save(order) {
    this.log(order);
    this.saved.push(order);
  }

  log(order) {
    console.log(order instanceof Order, order.price());
  }
}

module.exports = Store;
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save",
            "main -> totalOf",
            "totalOf -> withTax",
            // (`order.price()` in a file that never imports the model is
            // no call the graph draws: nothing says what `order` is.)
            "save -> log",
            "log -> price",
        ],
        &[
            "index.js -> lib/model.js",
            "index.js -> lib/pricing.js",
            "index.js -> lib/store.js",
            "lib/store.js -> lib/model.js",
        ],
        &["Order extends Priced"],
        &[],
    );
}

#[test]
fn every_graph_of_a_tsx_project() {
    let drawn = drawn(
        "everylang-tsx",
        &[
            (
                "package.json",
                "{\n  \"name\": \"shop\",\n  \"dependencies\": { \"react\": \"^19.0.0\" }\n}\n",
            ),
            (
                "src/App.tsx",
                r#"import Cart from "./components/Cart";
import type { Order } from "./types";

const order: Order = { lines: [{ id: "a", cents: 300 }] };

export function App() {
  return <Cart order={order} />;
}
"#,
            ),
            (
                "src/components/Cart.tsx",
                r#"import { useMemo } from "react";
import { totalOf } from "../lib/pricing";
import type { Order } from "../types";
import { LineRow, formatCents } from "./LineRow";

interface CartProps {
  order: Order;
}

export default function Cart({ order }: CartProps) {
  const total = useMemo(() => totalOf(order), [order]);
  return (
    <ul>
      {order.lines.map((line) => (
        <LineRow key={line.id} line={line} />
      ))}
      <li>{formatCents(total)}</li>
    </ul>
  );
}
"#,
            ),
            (
                "src/components/LineRow.tsx",
                r#"import type { Line } from "../types";

export function LineRow({ line }: { line: Line }) {
  return <li>{formatCents(line.cents)}</li>;
}

export function formatCents(cents: number): string {
  return (cents / 100).toFixed(2);
}
"#,
            ),
            (
                "src/lib/pricing.ts",
                r#"import type { Order } from "../types";

export function totalOf(order: Order): number {
  return withTax(order.lines.reduce((sum, line) => sum + line.cents, 0));
}

const withTax = (cents: number): number => cents + Math.floor(cents / 10);
"#,
            ),
            (
                "src/types.ts",
                r#"export interface Line {
  id: string;
  cents: number;
}

export interface Order {
  lines: Line[];
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "App -> Cart",
            "Cart -> LineRow",
            "Cart -> totalOf",
            "Cart -> formatCents",
            "LineRow -> formatCents",
            "totalOf -> withTax",
        ],
        &[
            "src/App.tsx -> src/components/Cart.tsx",
            "src/App.tsx -> src/types.ts",
            "src/components/Cart.tsx -> src/lib/pricing.ts",
            "src/components/Cart.tsx -> src/types.ts",
            "src/components/Cart.tsx -> src/components/LineRow.tsx",
            "src/components/LineRow.tsx -> src/types.ts",
            "src/lib/pricing.ts -> src/types.ts",
        ],
        &["Order uses Line", "CartProps uses Order"],
        &[],
    );
}

#[test]
fn every_graph_of_a_go_project() {
    let drawn = drawn(
        "everylang-go",
        &[
            ("go.mod", "module example.com/shop\n\ngo 1.22\n"),
            (
                "cmd/shop/main.go",
                r#"package main

import (
	"fmt"

	"example.com/shop/internal/model"
	"example.com/shop/internal/pricing"
	"example.com/shop/internal/store"
)

func main() {
	s := store.Open()
	order := model.NewOrder(300)
	s.Save(order)
	fmt.Println(pricing.TotalOf(order))
}
"#,
            ),
            (
                "internal/model/order.go",
                r#"package model

// Priced is anything with a price.
type Priced interface {
	Price() int
}

type Line struct {
	Cents int
}

type Order struct {
	Lines []Line
}

func NewOrder(cents int) *Order {
	return &Order{Lines: []Line{{Cents: cents}}}
}

func (o *Order) Price() int {
	sum := 0
	for _, line := range o.Lines {
		sum += line.Cents
	}
	return sum
}
"#,
            ),
            (
                "internal/pricing/pricing.go",
                r#"package pricing

import "example.com/shop/internal/model"

func TotalOf(p model.Priced) int {
	return withTax(p.Price())
}

func withTax(cents int) int {
	return cents + cents/10
}
"#,
            ),
            (
                "internal/store/store.go",
                r#"package store

import (
	"fmt"

	"example.com/shop/internal/model"
)

type Store struct {
	saved []*model.Order
}

func Open() *Store {
	return &Store{}
}

func (s *Store) Save(order *model.Order) {
	s.log(order)
	s.saved = append(s.saved, order)
}

func (s *Store) log(order *model.Order) {
	fmt.Println(order.Price())
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> Open",
            "main -> NewOrder",
            "main -> Save",
            "main -> TotalOf",
            "TotalOf -> withTax",
            "TotalOf -> Price",
            "Save -> log",
            "log -> Price",
        ],
        &[
            "cmd/shop/main.go -> internal/model",
            "cmd/shop/main.go -> internal/pricing",
            "cmd/shop/main.go -> internal/store",
            "internal/pricing/pricing.go -> internal/model",
            "internal/store/store.go -> internal/model",
        ],
        &["Order uses Line", "Store uses Order"],
        &[],
    );
}

#[test]
fn every_graph_of_a_java_project() {
    let drawn = drawn(
        "everylang-java",
        &[
            (
                "pom.xml",
                "<project>\n  <groupId>com.example</groupId>\n  <artifactId>shop</artifactId>\n  <version>0.1.0</version>\n</project>\n",
            ),
            (
                "src/main/java/com/example/shop/App.java",
                r#"package com.example.shop;

import com.example.shop.model.Order;
import com.example.shop.pricing.Pricing;
import com.example.shop.store.Store;

public class App {
    public static void main(String[] args) {
        Store store = new Store();
        Order order = new Order(300);
        store.save(order);
        System.out.println(Pricing.totalOf(order));
    }
}
"#,
            ),
            (
                "src/main/java/com/example/shop/model/Priced.java",
                "package com.example.shop.model;\n\npublic interface Priced {\n    int price();\n}\n",
            ),
            (
                "src/main/java/com/example/shop/model/Line.java",
                "package com.example.shop.model;\n\npublic record Line(int cents) {}\n",
            ),
            (
                "src/main/java/com/example/shop/model/Order.java",
                r#"package com.example.shop.model;

import java.util.ArrayList;
import java.util.List;

public class Order implements Priced {
    private final List<Line> lines = new ArrayList<>();

    public Order(int cents) {
        lines.add(new Line(cents));
    }

    @Override
    public int price() {
        int sum = 0;
        for (Line line : lines) {
            sum += line.cents();
        }
        return sum;
    }
}
"#,
            ),
            (
                "src/main/java/com/example/shop/pricing/Pricing.java",
                r#"package com.example.shop.pricing;

import com.example.shop.model.Priced;

public final class Pricing {
    private Pricing() {}

    public static int totalOf(Priced priced) {
        return withTax(priced.price());
    }

    private static int withTax(int cents) {
        return cents + cents / 10;
    }
}
"#,
            ),
            (
                "src/main/java/com/example/shop/store/Store.java",
                r#"package com.example.shop.store;

import com.example.shop.model.Order;
import java.util.ArrayList;
import java.util.List;

public class Store {
    private final List<Order> saved = new ArrayList<>();

    public void save(Order order) {
        log(order);
        saved.add(order);
    }

    private void log(Order order) {
        System.out.println(order.price());
    }
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save",
            "main -> totalOf",
            "totalOf -> withTax",
            "totalOf -> price",
            "save -> log",
            "log -> price",
        ],
        &[
            "src/main/java/com/example/shop/App.java -> src/main/java/com/example/shop/model/Order.java",
            "src/main/java/com/example/shop/App.java -> src/main/java/com/example/shop/pricing/Pricing.java",
            "src/main/java/com/example/shop/App.java -> src/main/java/com/example/shop/store/Store.java",
            "src/main/java/com/example/shop/pricing/Pricing.java -> src/main/java/com/example/shop/model/Priced.java",
            "src/main/java/com/example/shop/store/Store.java -> src/main/java/com/example/shop/model/Order.java",
        ],
        &["Order extends Priced", "Order uses Line", "Store uses Order"],
        &[],
    );
}

#[test]
fn every_graph_of_a_kotlin_project() {
    let drawn = drawn(
        "everylang-kotlin",
        &[
            (
                "build.gradle.kts",
                "plugins {\n    kotlin(\"jvm\") version \"2.0.0\"\n    application\n}\n",
            ),
            (
                "src/main/kotlin/com/example/shop/Main.kt",
                r#"package com.example.shop

import com.example.shop.model.Line
import com.example.shop.model.Order
import com.example.shop.pricing.totalOf
import com.example.shop.store.Store

fun main() {
    val store = Store()
    val order = Order(listOf(Line(300)))
    store.save(order)
    println(totalOf(order))
}
"#,
            ),
            (
                "src/main/kotlin/com/example/shop/model/Order.kt",
                r#"package com.example.shop.model

interface Priced {
    fun price(): Int
}

data class Line(val cents: Int)

class Order(private val lines: List<Line>) : Priced {
    override fun price(): Int = lines.sumOf { it.cents }
}
"#,
            ),
            (
                "src/main/kotlin/com/example/shop/pricing/Pricing.kt",
                r#"package com.example.shop.pricing

import com.example.shop.model.Priced

fun totalOf(priced: Priced): Int = withTax(priced.price())

private fun withTax(cents: Int): Int = cents + cents / 10
"#,
            ),
            (
                "src/main/kotlin/com/example/shop/store/Store.kt",
                r#"package com.example.shop.store

import com.example.shop.model.Order

class Store {
    private val saved = mutableListOf<Order>()

    fun save(order: Order) {
        log(order)
        saved.add(order)
    }

    private fun log(order: Order) {
        println(order.price())
    }
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save",
            "main -> totalOf",
            "totalOf -> withTax",
            "totalOf -> price",
            "save -> log",
            "log -> price",
        ],
        &[
            "src/main/kotlin/com/example/shop/Main.kt -> src/main/kotlin/com/example/shop/model/Order.kt",
            "src/main/kotlin/com/example/shop/Main.kt -> src/main/kotlin/com/example/shop/pricing/Pricing.kt",
            "src/main/kotlin/com/example/shop/Main.kt -> src/main/kotlin/com/example/shop/store/Store.kt",
            "src/main/kotlin/com/example/shop/pricing/Pricing.kt -> src/main/kotlin/com/example/shop/model/Order.kt",
            "src/main/kotlin/com/example/shop/store/Store.kt -> src/main/kotlin/com/example/shop/model/Order.kt",
        ],
        &["Order extends Priced", "Order uses Line", "Store uses Order"],
        &[],
    );
}

#[test]
fn every_graph_of_a_scala_project() {
    let drawn = drawn(
        "everylang-scala",
        &[
            ("build.sbt", "name := \"shop\"\nscalaVersion := \"3.4.2\"\n"),
            (
                "src/main/scala/shop/Main.scala",
                r#"package shop

import shop.model.{Line, Order}
import shop.pricing.Pricing
import shop.store.Store

object Main {
  def main(args: Array[String]): Unit = {
    val store = new Store()
    val order = Order(List(Line(300)))
    store.save(order)
    println(Pricing.totalOf(order))
  }
}
"#,
            ),
            (
                "src/main/scala/shop/model/Order.scala",
                r#"package shop.model

trait Priced {
  def price(): Int
}

final case class Line(cents: Int)

final case class Order(lines: List[Line]) extends Priced {
  def price(): Int = lines.map(_.cents).sum
}
"#,
            ),
            (
                "src/main/scala/shop/pricing/Pricing.scala",
                r#"package shop.pricing

import shop.model.Priced

object Pricing {
  def totalOf(priced: Priced): Int = withTax(priced.price())

  private def withTax(cents: Int): Int = cents + cents / 10
}
"#,
            ),
            (
                "src/main/scala/shop/store/Store.scala",
                r#"package shop.store

import scala.collection.mutable.ListBuffer
import shop.model.Order

class Store {
  private val saved = ListBuffer.empty[Order]

  def save(order: Order): Unit = {
    log(order)
    saved += order
  }

  private def log(order: Order): Unit = println(order.price())
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save",
            "main -> totalOf",
            "totalOf -> withTax",
            "totalOf -> price",
            "save -> log",
            "log -> price",
        ],
        &[
            "src/main/scala/shop/Main.scala -> src/main/scala/shop/model/Order.scala",
            "src/main/scala/shop/Main.scala -> src/main/scala/shop/pricing/Pricing.scala",
            "src/main/scala/shop/Main.scala -> src/main/scala/shop/store/Store.scala",
            "src/main/scala/shop/pricing/Pricing.scala -> src/main/scala/shop/model/Order.scala",
            "src/main/scala/shop/store/Store.scala -> src/main/scala/shop/model/Order.scala",
        ],
        &[
            "Order extends Priced",
            "Order uses Line",
            "Store uses Order",
        ],
        &[],
    );
}

#[test]
fn every_graph_of_a_c_project() {
    let drawn = drawn(
        "everylang-c",
        &[
            (
                "Makefile",
                "CFLAGS = -Iinclude -Wall\n\nshop: src/main.o src/order.o src/pricing.o src/store.o\n\t$(CC) -o $@ $^\n",
            ),
            (
                "include/order.h",
                r#"#ifndef ORDER_H
#define ORDER_H

#include <stddef.h>

typedef struct Line {
    int cents;
} Line;

typedef struct Order {
    Line *lines;
    size_t count;
} Order;

Order *order_new(int cents);
int order_price(const Order *order);
void order_free(Order *order);

#endif
"#,
            ),
            (
                "src/order.c",
                r#"#include <stdlib.h>

#include "order.h"

Order *order_new(int cents)
{
    Order *order = malloc(sizeof(Order));
    order->lines = malloc(sizeof(Line));
    order->lines[0].cents = cents;
    order->count = 1;
    return order;
}

int order_price(const Order *order)
{
    int sum = 0;
    for (size_t i = 0; i < order->count; i++) {
        sum += order->lines[i].cents;
    }
    return sum;
}

void order_free(Order *order)
{
    free(order->lines);
    free(order);
}
"#,
            ),
            (
                "src/pricing.h",
                "#ifndef PRICING_H\n#define PRICING_H\n\n#include \"order.h\"\n\nint total_of(const Order *order);\n\n#endif\n",
            ),
            (
                "src/pricing.c",
                r#"#include "pricing.h"

static int with_tax(int cents)
{
    return cents + cents / 10;
}

int total_of(const Order *order)
{
    return with_tax(order_price(order));
}
"#,
            ),
            (
                "src/store.h",
                r#"#ifndef STORE_H
#define STORE_H

#include "order.h"

struct Store {
    const Order *saved[16];
    int count;
};

void store_save(struct Store *store, const Order *order);

#endif
"#,
            ),
            (
                "src/store.c",
                r#"#include <stdio.h>

#include "store.h"

static void store_log(const Order *order)
{
    printf("%d\n", order_price(order));
}

void store_save(struct Store *store, const Order *order)
{
    store_log(order);
    store->saved[store->count++] = order;
}
"#,
            ),
            (
                "src/main.c",
                r#"#include <stdio.h>

#include "order.h"
#include "pricing.h"
#include "store.h"

int main(void)
{
    struct Store store = {0};
    Order *order = order_new(300);
    store_save(&store, order);
    printf("%d\n", total_of(order));
    order_free(order);
    return 0;
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> order_new",
            "main -> store_save",
            "main -> total_of",
            "main -> order_free",
            "total_of -> with_tax",
            "total_of -> order_price",
            "store_save -> store_log",
            "store_log -> order_price",
        ],
        &[
            "src/main.c -> include/order.h",
            "src/main.c -> src/pricing.h",
            "src/main.c -> src/store.h",
            "src/order.c -> include/order.h",
            "src/pricing.c -> src/pricing.h",
            "src/pricing.h -> include/order.h",
            "src/store.c -> src/store.h",
            "src/store.h -> include/order.h",
        ],
        &["Order uses Line", "Store uses Order"],
        &[],
    );
}

#[test]
fn every_graph_of_a_cpp_project() {
    let drawn = drawn(
        "everylang-cpp",
        &[
            (
                "CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.20)\nproject(shop CXX)\nadd_executable(shop src/main.cpp src/order.cpp src/pricing.cpp src/store.cpp)\ntarget_include_directories(shop PRIVATE include)\n",
            ),
            (
                "include/shop/order.hpp",
                r#"#pragma once

#include <vector>

namespace shop {

class Priced {
public:
    virtual ~Priced() = default;
    virtual int price() const = 0;
};

struct Line {
    int cents;
};

class Order : public Priced {
public:
    explicit Order(int cents);
    int price() const override;

private:
    std::vector<Line> lines_;
};

}  // namespace shop
"#,
            ),
            (
                "src/order.cpp",
                r#"#include "shop/order.hpp"

namespace shop {

Order::Order(int cents) : lines_{Line{cents}} {}

int Order::price() const {
    int sum = 0;
    for (const auto& line : lines_) {
        sum += line.cents;
    }
    return sum;
}

}  // namespace shop
"#,
            ),
            (
                "include/shop/pricing.hpp",
                "#pragma once\n\n#include \"shop/order.hpp\"\n\nnamespace shop {\n\nint total_of(const Priced& priced);\n\n}  // namespace shop\n",
            ),
            (
                "src/pricing.cpp",
                r#"#include "shop/pricing.hpp"

namespace shop {

namespace {

int with_tax(int cents) {
    return cents + cents / 10;
}

}  // namespace

int total_of(const Priced& priced) {
    return with_tax(priced.price());
}

}  // namespace shop
"#,
            ),
            (
                "include/shop/store.hpp",
                r#"#pragma once

#include <vector>

#include "order.hpp"

namespace shop {

class Store {
public:
    void save(const Order& order);

private:
    void log(const Order& order) const;

    std::vector<Order> saved_;
};

}  // namespace shop
"#,
            ),
            (
                "src/store.cpp",
                r#"#include "shop/store.hpp"

#include <iostream>

namespace shop {

void Store::save(const Order& order) {
    log(order);
    saved_.push_back(order);
}

void Store::log(const Order& order) const {
    std::cout << order.price() << '\n';
}

}  // namespace shop
"#,
            ),
            (
                "src/main.cpp",
                r#"#include <iostream>

#include "shop/order.hpp"
#include "shop/pricing.hpp"
#include "shop/store.hpp"

int main() {
    shop::Store store;
    shop::Order order{300};
    store.save(order);
    std::cout << shop::total_of(order) << '\n';
    return 0;
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save",
            "main -> total_of",
            "total_of -> with_tax",
            "total_of -> price",
            "save -> log",
            "log -> price",
        ],
        &[
            "src/main.cpp -> include/shop/order.hpp",
            "src/main.cpp -> include/shop/pricing.hpp",
            "src/main.cpp -> include/shop/store.hpp",
            "src/order.cpp -> include/shop/order.hpp",
            "src/pricing.cpp -> include/shop/pricing.hpp",
            "include/shop/pricing.hpp -> include/shop/order.hpp",
            "src/store.cpp -> include/shop/store.hpp",
            "include/shop/store.hpp -> include/shop/order.hpp",
        ],
        &[
            "Order extends Priced",
            "Order uses Line",
            "Store uses Order",
        ],
        &[],
    );
}

#[test]
fn every_graph_of_a_csharp_project() {
    let drawn = drawn(
        "everylang-csharp",
        &[
            (
                "Shop.csproj",
                "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <OutputType>Exe</OutputType>\n    <TargetFramework>net8.0</TargetFramework>\n  </PropertyGroup>\n</Project>\n",
            ),
            (
                "Program.cs",
                r#"using System;
using Shop.Models;
using Shop.Pricing;
using Shop.Storage;

namespace Shop;

public static class Program
{
    public static void Main(string[] args)
    {
        var store = new Store();
        var order = new Order(300);
        store.Save(order);
        Console.WriteLine(PriceCalculator.TotalOf(order));
    }
}
"#,
            ),
            (
                "Models/IPriced.cs",
                "namespace Shop.Models;\n\npublic interface IPriced\n{\n    int Price();\n}\n",
            ),
            (
                "Models/Line.cs",
                "namespace Shop.Models;\n\npublic record Line(int Cents);\n",
            ),
            (
                "Models/Order.cs",
                r#"using System.Collections.Generic;
using System.Linq;

namespace Shop.Models;

public class Order : IPriced
{
    private readonly List<Line> _lines = new();

    public Order(int cents)
    {
        _lines.Add(new Line(cents));
    }

    public int Price() => _lines.Sum(line => line.Cents);
}
"#,
            ),
            (
                "Pricing/PriceCalculator.cs",
                r#"using Shop.Models;

namespace Shop.Pricing;

public static class PriceCalculator
{
    public static int TotalOf(IPriced priced)
    {
        return WithTax(priced.Price());
    }

    private static int WithTax(int cents) => cents + cents / 10;
}
"#,
            ),
            (
                "Storage/Store.cs",
                r#"using System;
using System.Collections.Generic;
using Shop.Models;

namespace Shop.Storage
{
    public class Store
    {
        private readonly List<Order> _saved = new();

        public void Save(Order order)
        {
            Log(order);
            _saved.Add(order);
        }

        private void Log(Order order)
        {
            Console.WriteLine(order.Price());
        }
    }
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "Main -> Save",
            "Main -> TotalOf",
            "TotalOf -> WithTax",
            "TotalOf -> Price",
            "Save -> Log",
            "Log -> Price",
        ],
        &[
            "Program.cs -> namespace Shop.Models",
            "Program.cs -> namespace Shop.Pricing",
            "Program.cs -> namespace Shop.Storage",
            "Pricing/PriceCalculator.cs -> namespace Shop.Models",
            "Storage/Store.cs -> namespace Shop.Models",
        ],
        &[
            "Order extends IPriced",
            "Order uses Line",
            "Store uses Order",
        ],
        &[],
    );
}

#[test]
fn every_graph_of_a_php_project() {
    let drawn = drawn(
        "everylang-php",
        &[
            (
                "composer.json",
                "{\n  \"name\": \"acme/shop\",\n  \"autoload\": {\n    \"psr-4\": { \"Shop\\\\\": \"src/\" },\n    \"files\": [\"src/helpers.php\"]\n  }\n}\n",
            ),
            (
                "public/index.php",
                r#"<?php

require __DIR__ . '/../vendor/autoload.php';
require_once __DIR__ . '/../src/helpers.php';

use Shop\Model\Order;
use Shop\Pricing\Calculator;
use Shop\Store\Store;

function main(): void
{
    $store = new Store();
    $order = new Order(300);
    $store->save($order);
    echo format_cents(Calculator::totalOf($order)), "\n";
}

main();
"#,
            ),
            (
                "src/helpers.php",
                "<?php\n\nfunction format_cents(int $cents): string\n{\n    return number_format($cents / 100, 2);\n}\n",
            ),
            (
                "src/Model/Priced.php",
                "<?php\n\ndeclare(strict_types=1);\n\nnamespace Shop\\Model;\n\ninterface Priced\n{\n    public function price(): int;\n}\n",
            ),
            (
                "src/Model/Line.php",
                "<?php\n\nnamespace Shop\\Model;\n\nfinal class Line\n{\n    public function __construct(public readonly int $cents)\n    {\n    }\n}\n",
            ),
            (
                "src/Model/Order.php",
                r#"<?php

namespace Shop\Model;

class Order implements Priced
{
    /** @var Line[] */
    private array $lines = [];

    public function __construct(int $cents)
    {
        $this->lines[] = new Line($cents);
    }

    public function first(): Line
    {
        return $this->lines[0];
    }

    public function price(): int
    {
        $sum = 0;
        foreach ($this->lines as $line) {
            $sum += $line->cents;
        }
        return $sum;
    }
}
"#,
            ),
            (
                "src/Pricing/Calculator.php",
                r#"<?php

namespace Shop\Pricing;

use Shop\Model\Priced;

final class Calculator
{
    public static function totalOf(Priced $priced): int
    {
        return self::withTax($priced->price());
    }

    private static function withTax(int $cents): int
    {
        return $cents + intdiv($cents, 10);
    }
}
"#,
            ),
            (
                "src/Store/Store.php",
                r#"<?php

namespace Shop\Store;

use Shop\Model\Order;

class Store
{
    /** @var Order[] */
    private array $saved = [];

    public function save(Order $order): void
    {
        $this->log($order);
        $this->saved[] = $order;
    }

    private function log(Order $order): void
    {
        echo format_cents($order->price()), "\n";
    }
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save",
            "main -> totalOf",
            "main -> format_cents",
            "totalOf -> withTax",
            "totalOf -> price",
            "save -> log",
            "log -> price",
            "log -> format_cents",
        ],
        &[
            "public/index.php -> src/helpers.php",
            "public/index.php -> src/Model/Order.php",
            "public/index.php -> src/Pricing/Calculator.php",
            "public/index.php -> src/Store/Store.php",
            "src/Pricing/Calculator.php -> src/Model/Priced.php",
            "src/Store/Store.php -> src/Model/Order.php",
        ],
        &[
            "Order extends Priced",
            "Order uses Line",
            "Store uses Order",
        ],
        &[],
    );
}

#[test]
fn every_graph_of_a_ruby_project() {
    let drawn = drawn(
        "everylang-ruby",
        &[
            ("Gemfile", "source \"https://rubygems.org\"\n\ngemspec\n"),
            (
                "bin/shop",
                "#!/usr/bin/env ruby\n# frozen_string_literal: true\n\nrequire_relative \"../lib/shop\"\n\nShop.run\n",
            ),
            (
                "lib/shop.rb",
                r#"# frozen_string_literal: true

require "json"

require_relative "shop/priced"
require_relative "shop/line"
require_relative "shop/order"
require_relative "shop/pricing"
require_relative "shop/store"

module Shop
  def self.run
    store = Store.new
    order = Order.new(300)
    store.save(order)
    puts Pricing.total_of(order)
  end
end
"#,
            ),
            (
                "lib/shop/priced.rb",
                r#"module Shop
  module Priced
    def price
      raise NotImplementedError
    end

    def expensive?
      price > 1000
    end
  end
end
"#,
            ),
            (
                "lib/shop/line.rb",
                "module Shop\n  class Line\n    attr_reader :cents\n\n    def initialize(cents)\n      @cents = cents\n    end\n  end\nend\n",
            ),
            (
                "lib/shop/order.rb",
                r#"require "shop/line"

module Shop
  class Base
    def describe
      self.class.name
    end
  end

  class Order < Base
    include Priced

    attr_reader :lines

    def initialize(cents)
      @lines = [Line.new(cents)]
    end

    def price
      lines.sum(&:cents)
    end
  end
end
"#,
            ),
            (
                "lib/shop/pricing.rb",
                r#"module Shop
  module Pricing
    module_function

    def total_of(order)
      with_tax(order.price)
    end

    def with_tax(cents)
      cents + cents / 10
    end
  end
end
"#,
            ),
            (
                "lib/shop/store.rb",
                r#"module Shop
  class Store
    def initialize
      @saved = []
    end

    def save(order)
      log(order)
      @saved << order
    end

    private

    def log(order)
      puts order.price
    end
  end
end
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "run -> save",
            "run -> total_of",
            "total_of -> with_tax",
            "save -> log",
            "expensive? -> price",
        ],
        &[
            // (`bin/shop` has no extension: its `#!` line alone says it is
            // Ruby, and a file's language goes by its name.)
            "lib/shop.rb -> lib/shop/priced.rb",
            "lib/shop.rb -> lib/shop/line.rb",
            "lib/shop.rb -> lib/shop/order.rb",
            "lib/shop.rb -> lib/shop/pricing.rb",
            "lib/shop.rb -> lib/shop/store.rb",
            "lib/shop/order.rb -> lib/shop/line.rb",
        ],
        &["Order extends Base", "Order extends Priced"],
        &[],
    );
}

#[test]
fn every_graph_of_a_dart_project() {
    let drawn = drawn(
        "everylang-dart",
        &[
            (
                "pubspec.yaml",
                "name: shop\nversion: 0.1.0\nenvironment:\n  sdk: ^3.4.0\n",
            ),
            (
                "bin/shop.dart",
                r#"import 'dart:io';

import 'package:shop/shop.dart';

void main(List<String> args) {
  final store = Store();
  final order = Order([const Line(300)]);
  store.save(order);
  stdout.writeln(totalOf(order));
}
"#,
            ),
            (
                "lib/shop.dart",
                "library shop;\n\nexport 'src/model.dart';\nexport 'src/pricing.dart';\nexport 'src/store.dart';\n",
            ),
            (
                "lib/src/model.dart",
                r#"abstract class Priced {
  int price();
}

class Line {
  final int cents;
  const Line(this.cents);
}

mixin Described {
  String describe() => runtimeType.toString();
}

class Order with Described implements Priced {
  final List<Line> lines;

  Order(this.lines);

  @override
  int price() => lines.fold(0, (sum, line) => sum + line.cents);
}
"#,
            ),
            (
                "lib/src/pricing.dart",
                "import 'model.dart';\n\nint totalOf(Priced priced) => withTax(priced.price());\n\nint withTax(int cents) => cents + cents ~/ 10;\n",
            ),
            (
                "lib/src/store.dart",
                r#"import 'package:shop/src/model.dart';

class Store {
  final List<Order> _saved = [];

  void save(Order order) {
    _log(order);
    _saved.add(order);
  }

  void _log(Order order) {
    print(order.price());
  }
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save",
            "main -> totalOf",
            "totalOf -> withTax",
            "totalOf -> price",
            "save -> _log",
            "_log -> price",
        ],
        &[
            "bin/shop.dart -> lib/shop.dart",
            "lib/shop.dart -> lib/src/model.dart",
            "lib/shop.dart -> lib/src/pricing.dart",
            "lib/shop.dart -> lib/src/store.dart",
            "lib/src/pricing.dart -> lib/src/model.dart",
            "lib/src/store.dart -> lib/src/model.dart",
        ],
        &[
            "Order extends Priced",
            "Order extends Described",
            "Order uses Line",
            "Store uses Order",
        ],
        &[],
    );
}

#[test]
fn every_graph_of_a_zig_project() {
    let drawn = drawn(
        "everylang-zig",
        &[
            (
                "build.zig",
                r#"const std = @import("std");

pub fn build(b: *std.Build) void {
    const exe = b.addExecutable(.{
        .name = "shop",
        .root_source_file = b.path("src/main.zig"),
        .target = b.standardTargetOptions(.{}),
        .optimize = b.standardOptimizeOption(.{}),
    });
    b.installArtifact(exe);
}
"#,
            ),
            (
                "src/main.zig",
                r#"const std = @import("std");
const model = @import("model.zig");
const pricing = @import("pricing.zig");
const Store = @import("store.zig").Store;

pub fn main() !void {
    var store = Store.open(std.heap.page_allocator);
    const lines = [_]model.Line{.{ .cents = 300 }};
    const order = model.Order.init(&lines);
    try store.save(order);
    std.debug.print("{d}\n", .{pricing.totalOf(order)});
}
"#,
            ),
            (
                "src/model.zig",
                r#"pub const Line = struct {
    cents: u32,
};

pub const Order = struct {
    lines: []const Line,

    pub fn init(lines: []const Line) Order {
        return .{ .lines = lines };
    }

    pub fn price(self: Order) u32 {
        var sum: u32 = 0;
        for (self.lines) |line| {
            sum += line.cents;
        }
        return sum;
    }
};
"#,
            ),
            (
                "src/pricing.zig",
                r#"const model = @import("model.zig");

pub fn totalOf(order: model.Order) u32 {
    return withTax(order.price());
}

fn withTax(cents: u32) u32 {
    return cents + cents / 10;
}
"#,
            ),
            (
                "src/store.zig",
                r#"const std = @import("std");
const Order = @import("model.zig").Order;

pub const Store = struct {
    saved: std.ArrayList(Order),

    pub fn open(allocator: std.mem.Allocator) Store {
        return .{ .saved = std.ArrayList(Order).init(allocator) };
    }

    pub fn save(self: *Store, order: Order) !void {
        log(order);
        try self.saved.append(order);
    }

    fn log(order: Order) void {
        std.debug.print("{d}\n", .{order.price()});
    }
};
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> open",
            "main -> init",
            "main -> save",
            "main -> totalOf",
            "totalOf -> withTax",
            "totalOf -> price",
            "save -> log",
            "log -> price",
        ],
        &[
            "src/main.zig -> src/model.zig",
            "src/main.zig -> src/pricing.zig",
            "src/main.zig -> src/store.zig",
            "src/pricing.zig -> src/model.zig",
            "src/store.zig -> src/model.zig",
        ],
        &["Order uses Line", "Store uses Order"],
        &[],
    );
}

#[test]
fn every_graph_of_a_lean_project() {
    let drawn = drawn(
        "everylang-lean",
        &[
            (
                "lakefile.lean",
                "import Lake\nopen Lake DSL\n\npackage shop\n\nlean_lib Shop\n\n@[default_target]\nlean_exe shop where\n  root := `Main\n",
            ),
            (
                "Main.lean",
                r#"import Shop

open Shop

def main : IO Unit := do
  let order : Order := { label := "a", lines := [{ cents := 300 }] }
  IO.println (totalOf order)
"#,
            ),
            ("Shop.lean", "import Shop.Model\nimport Shop.Pricing\n"),
            (
                "Shop/Model.lean",
                r#"namespace Shop

structure Line where
  cents : Nat
  deriving Repr

structure Priced where
  label : String

structure Order extends Priced where
  lines : List Line

def Order.price (o : Order) : Nat :=
  o.lines.foldl (fun sum line => sum + line.cents) 0

end Shop
"#,
            ),
            (
                "Shop/Pricing.lean",
                r#"import Shop.Model

namespace Shop

def withTax (cents : Nat) : Nat :=
  cents + cents / 10

def totalOf (o : Order) : Nat :=
  withTax o.price

theorem withTax_ge (cents : Nat) : cents ≤ withTax cents := by
  unfold withTax
  omega

end Shop
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> totalOf",
            "totalOf -> withTax",
            "totalOf -> Order.price",
        ],
        &[
            "Main.lean -> Shop.lean",
            "Shop.lean -> Shop/Model.lean",
            "Shop.lean -> Shop/Pricing.lean",
            "Shop/Pricing.lean -> Shop/Model.lean",
        ],
        &["Order extends Priced", "Order uses Line"],
        &[],
    );
}

#[test]
fn every_graph_of_an_erlang_project() {
    let drawn = drawn(
        "everylang-erlang",
        &[
            ("rebar.config", "{erl_opts, [debug_info]}.\n{deps, []}.\n"),
            (
                "include/shop.hrl",
                "-record(line, {cents :: non_neg_integer()}).\n-record(order, {lines = [] :: [#line{}]}).\n",
            ),
            (
                "src/shop_app.erl",
                r#"-module(shop_app).
-behaviour(application).

-include("shop.hrl").

-export([start/2, stop/1, run/0]).

start(_Type, _Args) ->
    shop_sup:start_link().

stop(_State) ->
    ok.

run() ->
    Order = #order{lines = [#line{cents = 300}]},
    ok = shop_store:save(Order),
    shop_pricing:total_of(Order).
"#,
            ),
            (
                "src/shop_sup.erl",
                r#"-module(shop_sup).
-behaviour(supervisor).

-export([start_link/0, init/1]).

start_link() ->
    supervisor:start_link({local, ?MODULE}, ?MODULE, []).

init([]) ->
    Store = #{id => shop_store, start => {shop_store, start_link, []}},
    {ok, {#{strategy => one_for_one}, [Store]}}.
"#,
            ),
            (
                "src/shop_store.erl",
                r#"-module(shop_store).
-behaviour(gen_server).

-include("shop.hrl").

-export([start_link/0, save/1]).
-export([init/1, handle_call/3, handle_cast/2]).

start_link() ->
    gen_server:start_link({local, ?MODULE}, ?MODULE, [], []).

save(Order) ->
    gen_server:call(?MODULE, {save, Order}).

init([]) ->
    {ok, []}.

handle_call({save, Order}, _From, Saved) ->
    log(Order),
    {reply, ok, [Order | Saved]}.

handle_cast(_Msg, Saved) ->
    {noreply, Saved}.

log(Order) ->
    io:format("~p~n", [shop_pricing:price(Order)]).
"#,
            ),
            (
                "src/shop_pricing.erl",
                r#"-module(shop_pricing).

-include("shop.hrl").

-export([total_of/1, price/1]).

-spec total_of(#order{}) -> non_neg_integer().
total_of(Order) ->
    with_tax(price(Order)).

price(#order{lines = Lines}) ->
    lists:sum([Cents || #line{cents = Cents} <- Lines]).

with_tax(Cents) ->
    Cents + Cents div 10.
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "run -> save",
            "run -> total_of",
            "start -> start_link",
            "total_of -> with_tax",
            "total_of -> price",
            "handle_call -> log",
            "log -> price",
        ],
        &[
            "src/shop_app.erl -> include/shop.hrl",
            "src/shop_store.erl -> include/shop.hrl",
            "src/shop_pricing.erl -> include/shop.hrl",
            "src/shop_app.erl -> src/shop_sup.erl",
            "src/shop_app.erl -> src/shop_store.erl",
            "src/shop_app.erl -> src/shop_pricing.erl",
            "src/shop_store.erl -> src/shop_pricing.erl",
        ],
        &["order uses line"],
        &[],
    );
}

#[test]
fn every_graph_of_an_elixir_project() {
    let drawn = drawn(
        "everylang-elixir",
        &[
            (
                "mix.exs",
                "defmodule Shop.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :shop, version: \"0.1.0\", elixir: \"~> 1.16\"]\n  end\n\n  def application do\n    [mod: {Shop.Application, []}]\n  end\nend\n",
            ),
            (
                "lib/shop.ex",
                r#"defmodule Shop do
  alias Shop.{Order, Pricing, Store}

  def run do
    order = Order.new(300)
    :ok = Store.save(order)
    Pricing.total_of(order)
  end
end
"#,
            ),
            (
                "lib/shop/application.ex",
                r#"defmodule Shop.Application do
  use Application

  @impl true
  def start(_type, _args) do
    children = [Shop.Store]
    Supervisor.start_link(children, strategy: :one_for_one, name: Shop.Supervisor)
  end
end
"#,
            ),
            (
                "lib/shop/priced.ex",
                "defprotocol Shop.Priced do\n  @doc \"The price in cents.\"\n  def price(item)\nend\n",
            ),
            (
                "lib/shop/line.ex",
                "defmodule Shop.Line do\n  @enforce_keys [:cents]\n  defstruct [:cents]\n\n  @type t :: %__MODULE__{cents: non_neg_integer()}\nend\n",
            ),
            (
                "lib/shop/order.ex",
                r#"defmodule Shop.Order do
  alias Shop.Line

  defstruct lines: []

  @type t :: %__MODULE__{lines: [Line.t()]}

  @spec new(non_neg_integer()) :: t()
  def new(cents) do
    %__MODULE__{lines: [%Line{cents: cents}]}
  end
end

defimpl Shop.Priced, for: Shop.Order do
  def price(order) do
    order.lines |> Enum.map(& &1.cents) |> Enum.sum()
  end
end
"#,
            ),
            (
                "lib/shop/pricing.ex",
                r#"defmodule Shop.Pricing do
  alias Shop.Priced

  @spec total_of(Shop.Order.t()) :: non_neg_integer()
  def total_of(order) do
    order |> Priced.price() |> with_tax()
  end

  defp with_tax(cents), do: cents + div(cents, 10)
end
"#,
            ),
            (
                "lib/shop/store.ex",
                r#"defmodule Shop.Store do
  use GenServer

  alias Shop.{Order, Priced}

  def start_link(opts) do
    GenServer.start_link(__MODULE__, [], Keyword.put_new(opts, :name, __MODULE__))
  end

  @spec save(Order.t()) :: :ok
  def save(%Order{} = order) do
    GenServer.call(__MODULE__, {:save, order})
  end

  @impl true
  def init(saved), do: {:ok, saved}

  @impl true
  def handle_call({:save, order}, _from, saved) do
    log(order)
    {:reply, :ok, [order | saved]}
  end

  defp log(order) do
    IO.puts(Priced.price(order))
  end
end
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "run -> new",
            "run -> save",
            "run -> total_of",
            "total_of -> with_tax",
            "total_of -> price",
            "handle_call -> log",
            "log -> price",
        ],
        &[
            "lib/shop.ex -> lib/shop/order.ex",
            "lib/shop.ex -> lib/shop/pricing.ex",
            "lib/shop.ex -> lib/shop/store.ex",
            "lib/shop/order.ex -> lib/shop/line.ex",
            "lib/shop/order.ex -> lib/shop/priced.ex",
            "lib/shop/pricing.ex -> lib/shop/priced.ex",
            "lib/shop/store.ex -> lib/shop/order.ex",
            "lib/shop/store.ex -> lib/shop/priced.ex",
            "lib/shop/application.ex -> lib/shop/store.ex",
        ],
        &[
            "Shop.Order extends Shop.Priced",
            "Shop.Order uses Shop.Line",
        ],
        &[],
    );
}

/// A Rattle project: its crates are Bazel packages, named by their rules
/// (`fast-rates` is `fast_rates` in code, in the folder `rates`), a
/// module's own modules are in the folder of its name, a program is a
/// crate beside the library of its folder — and its ghost code and its
/// contracts take from AnTT, whose files take from one another, from a
/// library with a project file, and from the modules made of a crate's
/// code.
#[test]
fn every_graph_of_a_rattle_project() {
    let drawn = drawn(
        "everylang-rattle",
        &[
            ("MODULE.bazel", ""),
            (
                "shop/BUILD.bazel",
                r#"load("//bazel:rules.bzl", "rattle_binary", "rattle_library", "rattle_test")

rattle_library(
    name = "shop",
    deps = ["//rates:fast-rates"],
)

rattle_test(
    name = "shop_test",
    crate = ":shop",
)

rattle_binary(
    name = "till",
    root = "till/main.rt",
    deps = [":shop"],
)
"#,
            ),
            (
                "shop/src/lib.rt",
                r#"//! A shop's cart.

pub mod cart;
pub mod pricing;

pub use cart::Cart;
"#,
            ),
            (
                "shop/src/cart.rt",
                r#"use fast_rates::Priced;

mod lines;

pub use self::lines::Line;

ghost { from Rattle.shop.specs.Totals use IsTotal };

/// What is in the cart.
pub struct Cart {
    pub lines: Vec<Line>,
    total: u32,

    ghost adds_up: { IsTotal lines total },
}

impl Cart {
    pub fn new() -> Cart
        ensures { result ≡ 0 }
    {
        Cart { lines: Vec::new(), total: 0 }
    }

    pub fn add(&mut self, line: Line) {
        self.total = self.total + line.cost();
        self.lines.push(line);
    }
}

impl Priced for Cart {
    fn price(&self) -> u32 {
        self.total
    }
}
"#,
            ),
            (
                "shop/src/cart/lines.rt",
                r#"use super::Cart;

pub struct Line {
    pub cents: u32,
}

impl Line {
    pub fn cost(&self) -> u32 {
        self.cents
    }
}

pub fn first(cart: &Cart) -> u32 {
    let line = Line { cents: 1 };
    line.cost() + cart.price()
}
"#,
            ),
            (
                "shop/src/pricing.rt",
                r#"use crate::cart::Cart;
use fast_rates::{rate, Priced};

/// The cart's lines with the tax on them.
pub fn total_of(cart: &Cart) -> u32
    ensures { result ≡ specs.with_tax cart.now }
{
    with_tax(cart.price())
}

fn with_tax(cents: u32) -> u32 {
    cents + cents * rate() / 100
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_cart_costs_nothing() {
        assert!(total_of(&Cart::new()) == 0);
    }
}
"#,
            ),
            (
                "shop/till/main.rt",
                r#"use shop::pricing::total_of;
use shop::Cart;

fn main() {
    let cart = Cart::new();
    let _ = total_of(&cart);
}
"#,
            ),
            (
                "shop/specs/Lib.antt",
                r#"from Prim.Native.Nat use ℕ
from Rattle.fast_rates.specs use rate

pub mod Totals

pub with_tax : ℕ → ℕ
with_tax n = n + n * rate
"#,
            ),
            (
                "shop/specs/Totals.antt",
                r#"from Prim.Native.Nat use ℕ
from std.List use List, sum

pub IsTotal : List ℕ → ℕ → Type 0
IsTotal lines total = sum lines ≡ total
"#,
            ),
            (
                "shop/proofs/Lib.antt",
                r#"from Rattle.shop.specs.Totals use IsTotal
from Rattle.shop.contracts use total_of
from crate.proofs.Sums use sums_agree

pub mod Sums
"#,
            ),
            (
                "shop/proofs/Sums.antt",
                r#"from Prim.Native.Nat use ℕ
from std.List use List

pub sums_agree : List ℕ → Type 0
sums_agree lines = lines ≡ lines
"#,
            ),
            (
                "rates/BUILD.bazel",
                "rattle_library(name = \"fast-rates\")\n",
            ),
            (
                "rates/src/lib.rt",
                r#"/// What has a price.
pub trait Priced {
    fn price(&self) -> u32;
}

pub fn rate() -> u32 {
    10
}
"#,
            ),
            (
                "rates/specs/Lib.antt",
                r#"from Prim.Native.Nat use ℕ

pub rate : ℕ
rate = 10
"#,
            ),
            ("lib/antt-project.json", "{\"name\": \"std\"}\n"),
            ("lib/src/Lib.antt", "pub mod List\n"),
            (
                "lib/src/List.antt",
                r#"from Prim.Native.Nat use ℕ

pub data List (A : Type 0) : Type 0 where
  nil : List A
  cons : A → List A → List A

pub sum : List ℕ → ℕ
sum nil = 0
sum (cons x xs) = x + sum xs
"#,
            ),
        ],
    );
    // (What is built into AnTT is no file's.)
    let outside: Vec<&str> = drawn.external.iter().map(String::as_str).collect();
    assert_eq!(outside, ["Prim"], "{}", drawn.said());
    drawn.has(
        &[
            "main -> new",
            "main -> total_of",
            "total_of -> with_tax",
            "total_of -> price",
            "with_tax -> rate",
            "add -> cost",
            "first -> cost",
            "an_empty_cart_costs_nothing -> total_of",
            "an_empty_cart_costs_nothing -> new",
        ],
        &[
            "shop/src/lib.rt -> shop/src/cart.rt",
            "shop/src/lib.rt -> shop/src/pricing.rt",
            // A module's own, in the folder of its name.
            "shop/src/cart.rt -> shop/src/cart/lines.rt",
            "shop/src/cart/lines.rt -> shop/src/cart.rt",
            // Another crate, by its rule's name.
            "shop/src/cart.rt -> rates/src/lib.rt",
            "shop/src/pricing.rt -> rates/src/lib.rt",
            "shop/src/pricing.rt -> shop/src/cart.rt",
            // A program names the library of its folder.
            "shop/till/main.rt -> shop/src/pricing.rt",
            // What ghost code takes from AnTT, and a contract from the
            // crate's own specifications.
            "shop/src/cart.rt -> shop/specs/Totals.antt",
            "shop/src/pricing.rt -> shop/specs/Lib.antt",
            // AnTT's: a module that is a file, another crate's
            // specifications, a library's module, a crate's proofs, and
            // what is made of its code.
            "shop/specs/Lib.antt -> shop/specs/Totals.antt",
            "shop/specs/Lib.antt -> rates/specs/Lib.antt",
            "shop/specs/Totals.antt -> lib/src/List.antt",
            "shop/proofs/Lib.antt -> shop/specs/Totals.antt",
            "shop/proofs/Lib.antt -> shop/proofs/Sums.antt",
            "shop/proofs/Lib.antt -> shop/src/lib.rt",
            "shop/proofs/Sums.antt -> lib/src/List.antt",
            "lib/src/Lib.antt -> lib/src/List.antt",
        ],
        &["Cart extends Priced", "Cart uses Line"],
        &[
            // A name in scope is nothing of another file's.
            "shop/specs/Totals.antt -> shop/specs/Totals.antt",
            "lib/src/List.antt -> lib/src/List.antt",
        ],
    );
}

/// (Checked, and its test run, by Blood 0.0.26 as it stands.)
#[test]
fn every_graph_of_a_blood_project() {
    let drawn = drawn(
        "everylang-blood",
        &[
            (
                "package.blood",
                r#"Package {
    name: "shop"
    src: "src"
    entry: "shop.main"
}
"#,
            ),
            (
                "src/main.blood",
                r#"namespace shop

pub fn run() -> u64 {
    let order = shop.model.Order.new()
    shop.pricing.total_of(order)
}

/// A namespace under this one, by the name after it.
pub fn limits() -> u64 { model.limit() + pricing.Fee.flat() }

pub fn main() -> u8 needs { std.sys.Stdio } {
    let total = run()
    std.sys.Stdio.eprintln("$total")
    0
}

test "an order costs its lines and tax" {
    assert run() == 4
}
"#,
            ),
            (
                "src/pricing.blood",
                r#"namespace shop.pricing

priv fn with_tax(amount: u64) -> u64 { shop.rounding.even(amount + amount / 10) }

/// To the even number at or under `n`: of another namespace by its name.
pub fn shop.rounding.even(n: u64) -> u64 { n - n % 2 }

pub fn total_of(order: shop.model.Order) -> u64 { with_tax(order.price()) }

pub struct Fee { n: u64 }

pub fn Fee.flat() -> u64 { 1 }
"#,
            ),
            (
                "src/model.blood",
                r#"namespace shop.model

/// What has a price.
pub trait Priced {
    fn price(p: Self) -> u64;
}

pub struct Line { cost: u64 }

pub struct Order { lines: Vec<Line>, tax: u64 }

pub fn Order.new() -> Order { Order { lines: [Line { cost: 3 }], tax: 2 } }

impl Priced for Order {
    fn price(p: Self) -> u64 { sum(p.lines) + p.tax }
}

priv fn sum(lines: Vec<Line>) -> u64 {
    let total = 0u64
    for l in lines { total = total + l.cost }
    total
}

pub fn limit() -> u64 { 9 }
"#,
            ),
        ],
    );
    // (`model` and `pricing`, named from `shop`, are its own: no packages.)
    let outside: Vec<&str> = drawn.external.iter().map(String::as_str).collect();
    assert_eq!(outside, ["std"], "{}", drawn.said());
    drawn.has(
        &[
            "main -> run",
            // A namespace under the caller's, by the name after it.
            "limits -> limit",
            "limits -> flat",
            "an order costs its lines and tax -> run",
            "run -> new",
            "run -> total_of",
            "total_of -> with_tax",
            "total_of -> price",
            "price -> sum",
            // A function put in another namespace by its name.
            "with_tax -> even",
        ],
        &[
            "src/main.blood -> namespace shop.model",
            "src/main.blood -> namespace shop.pricing",
            "src/pricing.blood -> namespace shop.model",
        ],
        &["Order extends Priced", "Order uses Line"],
        // A file's own namespace is no dependency of it — the one a
        // function's name puts it in neither — nor is a value's member a
        // namespace.
        &[
            "src/main.blood -> namespace shop",
            "src/model.blood -> namespace shop.model",
            "src/pricing.blood -> namespace shop.rounding",
        ],
    );
}

/// (Verified and run by Dafny 4.11 as it stands.)
#[test]
fn every_graph_of_a_dafny_project() {
    let drawn = drawn(
        "everylang-dafny",
        &[
            (
                "src/main.dfy",
                r#"include "pricing.dfy"
include "model.dfy"

module Shop {
  import Model
  import P = Pricing

  method Run() returns (total: nat)
  {
    var order := new Model.Order([Model.Line(3)]);
    total := P.TotalOf(order);
  }

  method Main()
  {
    var total := Run();
    print total, "\n";
  }
}
"#,
            ),
            (
                "src/pricing.dfy",
                r#"include "model.dfy"

module Pricing {
  import opened Model

  function WithTax(amount: nat): nat {
    amount + amount / 10
  }

  method TotalOf(order: Order) returns (total: nat)
  {
    total := WithTax(order.Price());
  }
}
"#,
            ),
            (
                "src/model.dfy",
                r#"module Model {
  /** What has a price. */
  trait Priced {
    function Price(): nat
      reads this
  }

  datatype Line = Line(cost: nat)

  class Order extends Priced {
    var lines: seq<Line>
    const tax: nat

    constructor (lines: seq<Line>)
      ensures this.lines == lines
    {
      this.lines := lines;
      this.tax := 2;
    }

    function Price(): nat
      reads this
    {
      Sum(lines) + tax
    }
  }

  function Sum(lines: seq<Line>): nat {
    if lines == [] then 0 else lines[0].cost + Sum(lines[1..])
  }
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "Main -> Run",
            "Run -> constructor",
            "Run -> TotalOf",
            "TotalOf -> WithTax",
            "TotalOf -> Price",
            "Price -> Sum",
            "Sum -> Sum",
        ],
        &[
            "src/main.dfy -> src/model.dfy",
            "src/main.dfy -> src/pricing.dfy",
            "src/pricing.dfy -> src/model.dfy",
        ],
        &["Order extends Priced", "Order uses Line"],
        &[],
    );
}

/// (Compiled by solc 0.8.39 as it stands.)
#[test]
fn every_graph_of_a_solidity_project() {
    let drawn = drawn(
        "everylang-solidity",
        &[
            (
                "src/Token.sol",
                r#"// SPDX-License-Identifier: MIT
pragma solidity ^0.8.24;

import {Owned} from "./Owned.sol";
import {Fees} from "./lib/Fees.sol";

/// @notice A token with an owner, who mints it.
contract Token is Owned {
    using Fees for uint256;

    mapping(address => uint256) public balanceOf;

    constructor() Owned(msg.sender) {}

    function mint(address to, uint256 amount) external onlyOwner {
        balanceOf[to] += amount.afterFee();
    }
}
"#,
            ),
            (
                "src/Owned.sol",
                r#"// SPDX-License-Identifier: MIT
pragma solidity ^0.8.24;

abstract contract Owned {
    address public owner;

    error NotOwner();

    constructor(address owner_) {
        owner = owner_;
    }

    modifier onlyOwner() {
        if (msg.sender != owner) revert NotOwner();
        _;
    }
}
"#,
            ),
            (
                "src/lib/Fees.sol",
                r#"// SPDX-License-Identifier: MIT
pragma solidity ^0.8.24;

library Fees {
    function afterFee(uint256 amount) internal pure returns (uint256) {
        return amount - fee(amount);
    }

    function fee(uint256 amount) internal pure returns (uint256) {
        return amount / 100;
    }
}
"#,
            ),
            (
                "test/Token.t.sol",
                r#"// SPDX-License-Identifier: MIT
pragma solidity ^0.8.24;

import {Token} from "../src/Token.sol";

contract TokenTest {
    Token token;

    function setUp() public {
        token = new Token();
    }

    function test_Mint() public {
        token.mint(address(1), 100);
    }
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "mint -> onlyOwner",
            "mint -> afterFee",
            "afterFee -> fee",
            "constructor -> constructor",
            "setUp -> constructor",
            "test_Mint -> mint",
        ],
        &[
            "src/Token.sol -> src/Owned.sol",
            "src/Token.sol -> src/lib/Fees.sol",
            "test/Token.t.sol -> src/Token.sol",
        ],
        &["Token extends Owned", "TokenTest uses Token"],
        &["mint -> fee"],
    );
}

#[test]
fn every_graph_of_a_lua_project() {
    let drawn = drawn(
        "everylang-lua",
        &[
            (
                "shop-dev-1.rockspec",
                "package = \"shop\"\nversion = \"dev-1\"\nsource = { url = \"git+https://example.com/shop\" }\nbuild = {\n  type = \"builtin\",\n  modules = {\n    [\"shop\"] = \"src/shop/init.lua\",\n    [\"shop.order\"] = \"src/shop/order.lua\",\n  },\n}\n",
            ),
            (
                "main.lua",
                r#"local shop = require("shop")
local Order = require("shop.order")

local function run()
  local order = Order.new(300)
  shop.store:save(order)
  return shop.pricing.total_of(order)
end

print(run())
"#,
            ),
            (
                "src/shop/init.lua",
                r#"local M = {}

M.store = require("shop.store")
M.pricing = require("shop.pricing")

return M
"#,
            ),
            (
                "src/shop/model.lua",
                r#"---@class Model
local Model = {}
Model.__index = Model

function Model:describe()
  return tostring(self.id)
end

return Model
"#,
            ),
            (
                "src/shop/order.lua",
                r#"local Model = require("shop.model")
local Line = require "shop.line"

---@class Order : Model
local Order = setmetatable({}, { __index = Model })
Order.__index = Order

function Order.new(cents)
  local self = setmetatable({ lines = {} }, Order)
  self:add(Line.new(cents))
  return self
end

function Order:add(line)
  table.insert(self.lines, line)
  return self
end

return Order
"#,
            ),
            (
                "src/shop/line.lua",
                r#"local Line = {}
Line.__index = Line

function Line.new(cents)
  return setmetatable({ cents = cents }, Line)
end

return Line
"#,
            ),
            (
                "src/shop/pricing.lua",
                r#"local pricing = {}

local function with_tax(cents)
  return cents + cents // 10
end

function pricing.price(order)
  local sum = 0
  for _, line in ipairs(order.lines) do
    sum = sum + line.cents
  end
  return sum
end

function pricing.total_of(order)
  return with_tax(pricing.price(order))
end

return pricing
"#,
            ),
            (
                "src/shop/store.lua",
                r#"local ok, json = pcall(require, "cjson")
local pricing = require("shop.pricing")

local Store = { saved = {} }

function Store:save(order)
  self:log(order)
  self.saved[#self.saved + 1] = order
end

function Store:log(order)
  print(ok and json.encode(order) or pricing.price(order))
end

return Store
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "run -> new",
            "run -> save",
            "run -> total_of",
            "new -> add",
            "total_of -> with_tax",
            "total_of -> price",
            "save -> log",
            "log -> price",
        ],
        &[
            "main.lua -> src/shop/init.lua",
            "main.lua -> src/shop/order.lua",
            "src/shop/init.lua -> src/shop/store.lua",
            "src/shop/init.lua -> src/shop/pricing.lua",
            "src/shop/order.lua -> src/shop/model.lua",
            "src/shop/order.lua -> src/shop/line.lua",
            "src/shop/store.lua -> src/shop/pricing.lua",
        ],
        &["Order extends Model"],
        &["log -> encode", "new -> describe"],
    );
    assert!(
        drawn.external.iter().any(|e| e.contains("cjson")),
        "{}",
        drawn.said()
    );
}

#[test]
fn every_graph_of_a_swift_project() {
    let drawn = drawn(
        "everylang-swift",
        &[
            (
                "Package.swift",
                "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(\n    name: \"Shop\",\n    products: [.executable(name: \"shop\", targets: [\"ShopCLI\"])],\n    targets: [\n        .target(name: \"Shop\"),\n        .executableTarget(name: \"ShopCLI\", dependencies: [\"Shop\"]),\n        .testTarget(name: \"ShopTests\", dependencies: [\"Shop\"]),\n    ]\n)\n",
            ),
            (
                "Sources/Shop/Priced.swift",
                r#"/// What has a price.
public protocol Priced {
    var cents: Int { get }
}

extension Priced {
    /// The price with tax.
    public func taxed() -> Int {
        withTax(cents)
    }
}

func withTax(_ cents: Int) -> Int {
    cents + cents / 10
}
"#,
            ),
            (
                "Sources/Shop/Item.swift",
                r#"public struct Item: Priced {
    public let name: String
    public let cents: Int

    public init(name: String, cents: Int) {
        self.name = name
        self.cents = cents
    }
}
"#,
            ),
            (
                "Sources/Shop/Cart.swift",
                r#"import Foundation

public class Base {
    public init() {}
}

public final class Cart: Base {
    private(set) var items: [Item] = []

    public func add(_ item: Item) {
        items.append(item)
    }

    public func total() -> Int {
        items.map { $0.taxed() }.reduce(0, +)
    }
}

extension Cart: CustomStringConvertible, Priced {
    public var description: String { "\(total())" }
    public var cents: Int { total() }
}
"#,
            ),
            (
                "Sources/ShopCLI/main.swift",
                r#"import Shop

let cart = Cart()
cart.add(Item(name: "tea", cents: 300))
print(cart.total())
"#,
            ),
            (
                "Tests/ShopTests/CartTests.swift",
                r#"import XCTest
@testable import Shop

final class CartTests: XCTestCase {
    func testTotal() {
        let cart = Cart()
        cart.add(Item(name: "tea", cents: 100))
        XCTAssertEqual(cart.total(), 110)
    }
}
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "taxed -> withTax",
            "total -> taxed",
            "testTotal -> add",
            "testTotal -> total",
            "testTotal -> init",
        ],
        &[
            "Sources/ShopCLI/main.swift -> Sources/Shop",
            "Tests/ShopTests/CartTests.swift -> Sources/Shop",
        ],
        &[
            "Item extends Priced",
            "Cart extends Base",
            "Cart extends Priced",
            "Cart uses Item",
        ],
        &["Sources/Shop/Cart.swift -> Sources/Shop"],
    );
    assert!(drawn.external.contains("XCTest") && drawn.external.contains("Foundation"));
}

#[test]
fn every_graph_of_a_haskell_project() {
    let drawn = drawn(
        "everylang-haskell",
        &[
            (
                "shop.cabal",
                "cabal-version: 2.4\nname: shop\nversion: 0.1.0\n\nlibrary\n  hs-source-dirs: src\n  exposed-modules: Shop.Model, Shop.Pricing, Shop.Store\n  build-depends: base\n\nexecutable shop\n  hs-source-dirs: app\n  main-is: Main.hs\n  build-depends: base, shop\n",
            ),
            (
                "app/Main.hs",
                r#"module Main (main) where

import Shop.Model (newOrder)
import Shop.Pricing (totalOf)
import qualified Shop.Store as Store

main :: IO ()
main = do
  let order = newOrder 300
  _ <- Store.save order Store.emptyStore
  print (totalOf order)
"#,
            ),
            (
                "src/Shop/Model.hs",
                r#"module Shop.Model
  ( Line (..)
  , Order (..)
  , Priced (..)
  , newOrder
  ) where

class Priced a where
  price :: a -> Int

newtype Line = Line {cents :: Int}
  deriving (Show, Eq)

data Order = Order
  { orderLines :: [Line]
  }
  deriving (Show)

instance Priced Order where
  price order = sum (map cents (orderLines order))

newOrder :: Int -> Order
newOrder c = Order [Line c]
"#,
            ),
            (
                "src/Shop/Pricing.hs",
                r#"module Shop.Pricing (totalOf) where

import Shop.Model (Priced (..))

totalOf :: Priced a => a -> Int
totalOf item = withTax (price item)

withTax :: Int -> Int
withTax c = c + c `div` 10
"#,
            ),
            (
                "src/Shop/Store.hs",
                r#"module Shop.Store (Store, emptyStore, save) where

import qualified Shop.Model as Model

newtype Store = Store [Model.Order]

emptyStore :: Store
emptyStore = Store []

save :: Model.Order -> Store -> IO Store
save order (Store saved) = do
  logOrder order
  pure (Store (order : saved))

logOrder :: Model.Order -> IO ()
logOrder order = print (Model.price order)
"#,
            ),
        ],
    );
    drawn.has(
        &[
            "main -> newOrder",
            "main -> save",
            "main -> totalOf",
            "totalOf -> withTax",
            "totalOf -> price",
            "save -> logOrder",
            "logOrder -> price",
        ],
        &[
            "app/Main.hs -> src/Shop/Model.hs",
            "app/Main.hs -> src/Shop/Pricing.hs",
            "app/Main.hs -> src/Shop/Store.hs",
            "src/Shop/Pricing.hs -> src/Shop/Model.hs",
            "src/Shop/Store.hs -> src/Shop/Model.hs",
        ],
        &["Order uses Line", "Store uses Order"],
        &[],
    );
}

#[test]
fn every_graph_of_a_bash_project() {
    let drawn = drawn(
        "everylang-bash",
        &[
            (
                "bin/shop.sh",
                r#"#!/usr/bin/env bash
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$HERE/../lib/pricing.sh"
. "$(dirname "$0")/../lib/store.sh"

cleanup() {
  rm -f "${SHOP_TMP:-/tmp/shop.tmp}"
}

main() {
  trap cleanup EXIT
  local cents=300
  save_order "$cents"
  total_of "$cents"
  "$HERE/report.sh" "$cents"
}

main "$@"
"#,
            ),
            (
                "bin/report.sh",
                "#!/usr/bin/env bash\n\nsource /etc/os-release\necho \"report for $1 on $NAME\"\n",
            ),
            (
                "lib/pricing.sh",
                "#!/usr/bin/env bash\n\nwith_tax() {\n  echo $(( $1 + $1 / 10 ))\n}\n\ntotal_of() {\n  with_tax \"$1\"\n}\n",
            ),
            (
                "lib/store.sh",
                "#!/usr/bin/env bash\n\nfunction log_order {\n  printf 'saved %s\\n' \"$1\" >&2\n}\n\nsave_order() {\n  log_order \"$1\"\n  echo \"$1\" >> \"${SHOP_DB:-/tmp/shop.db}\"\n}\n",
            ),
        ],
    );
    drawn.has(
        &[
            "main -> save_order",
            "main -> total_of",
            "total_of -> with_tax",
            "save_order -> log_order",
            "main -> cleanup",
        ],
        &[
            "bin/shop.sh -> lib/pricing.sh",
            "bin/shop.sh -> lib/store.sh",
            "bin/shop.sh -> bin/report.sh",
        ],
        &[],
        &[],
    );
    assert!(
        drawn.external.contains("/etc/os-release"),
        "a file of the machine's is outside the project:\n{}",
        drawn.said()
    );
}

#[test]
fn every_graph_of_a_sql_project() {
    let drawn = drawn(
        "everylang-sql",
        &[
            (
                "db/schema.sql",
                r#"CREATE TABLE customers (
    id BIGSERIAL PRIMARY KEY,
    email TEXT NOT NULL UNIQUE
);

CREATE TABLE orders (
    id BIGSERIAL PRIMARY KEY,
    customer_id BIGINT NOT NULL REFERENCES customers (id),
    placed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE order_lines (
    id BIGSERIAL PRIMARY KEY,
    order_id BIGINT NOT NULL,
    cents INTEGER NOT NULL,
    CONSTRAINT fk_order FOREIGN KEY (order_id) REFERENCES orders (id) ON DELETE CASCADE
);
"#,
            ),
            (
                "db/views.sql",
                r#"CREATE VIEW order_totals AS
SELECT o.id AS order_id, SUM(l.cents) AS cents
FROM orders o
JOIN order_lines l ON l.order_id = o.id
GROUP BY o.id;

CREATE FUNCTION with_tax(cents INTEGER) RETURNS INTEGER AS $$
    SELECT cents + cents / 10;
$$ LANGUAGE SQL;

CREATE FUNCTION total_of(wanted BIGINT) RETURNS INTEGER AS $$
    SELECT with_tax(cents::INTEGER) FROM order_totals WHERE order_id = wanted;
$$ LANGUAGE SQL;
"#,
            ),
        ],
    );
    drawn.has(
        &["total_of -> with_tax"],
        &[],
        &[
            "orders uses customers",
            "order_lines uses orders",
            "order_totals uses orders",
            "order_totals uses order_lines",
        ],
        &[],
    );
}

#[test]
fn every_graph_of_a_vue_project() {
    let drawn = drawn(
        "everylang-vue",
        &[
            (
                "package.json",
                "{\n  \"name\": \"shop\",\n  \"dependencies\": { \"vue\": \"^3.4.0\" }\n}\n",
            ),
            (
                "tsconfig.json",
                "{\n  \"compilerOptions\": { \"baseUrl\": \".\", \"paths\": { \"@/*\": [\"src/*\"] } }\n}\n",
            ),
            (
                "src/main.ts",
                "import { createApp } from \"vue\";\nimport App from \"./App.vue\";\n\ncreateApp(App).mount(\"#app\");\n",
            ),
            (
                "src/App.vue",
                r#"<script setup lang="ts">
import { ref } from "vue";
import CartView from "./components/CartView.vue";
import type { Order } from "./types";

const order = ref<Order>({ lines: [{ id: "a", cents: 300 }] });
</script>

<template>
  <CartView :order="order" />
</template>
"#,
            ),
            (
                "src/components/CartView.vue",
                r#"<script setup lang="ts">
import { computed } from "vue";
import { totalOf, formatCents } from "@/lib/pricing";
import type { Order } from "../types";
import LineRow from "./LineRow.vue";

const props = defineProps<{ order: Order }>();
const total = computed(() => totalOf(props.order));

function label(): string {
  return formatCents(total.value);
}
</script>

<template>
  <ul>
    <LineRow v-for="line in props.order.lines" :key="line.id" :line="line" />
    <li>{{ label() }}</li>
  </ul>
</template>
"#,
            ),
            (
                "src/components/LineRow.vue",
                r#"<script>
import { formatCents } from "../lib/pricing";

export default {
  name: "LineRow",
  props: { line: { type: Object, required: true } },
  methods: {
    shown() {
      return formatCents(this.line.cents);
    },
  },
};
</script>

<template>
  <li>{{ shown() }}</li>
</template>
"#,
            ),
            (
                "src/lib/pricing.ts",
                r#"import type { Order } from "../types";

export function totalOf(order: Order): number {
  return withTax(order.lines.reduce((sum, line) => sum + line.cents, 0));
}

function withTax(cents: number): number {
  return cents + Math.floor(cents / 10);
}

export function formatCents(cents: number): string {
  return (cents / 100).toFixed(2);
}
"#,
            ),
            (
                "src/types.ts",
                "export interface Line {\n  id: string;\n  cents: number;\n}\n\nexport interface Order {\n  lines: Line[];\n}\n",
            ),
        ],
    );
    drawn.has(
        &[
            "label -> formatCents",
            "shown -> formatCents",
            "totalOf -> withTax",
        ],
        &[
            "src/main.ts -> src/App.vue",
            "src/App.vue -> src/components/CartView.vue",
            "src/App.vue -> src/types.ts",
            "src/components/CartView.vue -> src/lib/pricing.ts",
            "src/components/CartView.vue -> src/types.ts",
            "src/components/CartView.vue -> src/components/LineRow.vue",
            "src/components/LineRow.vue -> src/lib/pricing.ts",
            "src/lib/pricing.ts -> src/types.ts",
        ],
        &["Order uses Line"],
        &[],
    );
    assert!(drawn.maps.contains("components"), "{}", drawn.said());
}

#[test]
fn every_graph_of_a_svelte_project() {
    let drawn = drawn(
        "everylang-svelte",
        &[
            (
                "package.json",
                "{\n  \"name\": \"shop\",\n  \"devDependencies\": { \"svelte\": \"^4.2.0\", \"@sveltejs/kit\": \"^2.0.0\" }\n}\n",
            ),
            (
                "src/routes/+page.svelte",
                r#"<script lang="ts">
  import Cart from "$lib/Cart.svelte";
  import type { Order } from "$lib/types";

  const order: Order = { lines: [{ id: "a", cents: 300 }] };
</script>

<Cart {order} />
"#,
            ),
            (
                "src/lib/Cart.svelte",
                r#"<script lang="ts">
  import LineRow from "./LineRow.svelte";
  import { formatCents, totalOf } from "./pricing";
  import type { Order } from "./types";

  export let order: Order;

  $: total = totalOf(order);

  function label(): string {
    return formatCents(total);
  }
</script>

<ul>
  {#each order.lines as line (line.id)}
    <LineRow {line} />
  {/each}
  <li>{label()}</li>
</ul>
"#,
            ),
            (
                "src/lib/LineRow.svelte",
                r#"<script lang="ts">
  import { formatCents } from "$lib/pricing";
  import type { Line } from "$lib/types";

  export let line: Line;
</script>

<li>{formatCents(line.cents)}</li>
"#,
            ),
            (
                "src/lib/pricing.ts",
                r#"import type { Order } from "./types";

export function totalOf(order: Order): number {
  return withTax(order.lines.reduce((sum, line) => sum + line.cents, 0));
}

function withTax(cents: number): number {
  return cents + Math.floor(cents / 10);
}

export function formatCents(cents: number): string {
  return (cents / 100).toFixed(2);
}
"#,
            ),
            (
                "src/lib/types.ts",
                "export interface Line {\n  id: string;\n  cents: number;\n}\n\nexport interface Order {\n  lines: Line[];\n}\n",
            ),
        ],
    );
    drawn.has(
        &["label -> formatCents", "totalOf -> withTax"],
        &[
            "src/routes/+page.svelte -> src/lib/Cart.svelte",
            "src/routes/+page.svelte -> src/lib/types.ts",
            "src/lib/Cart.svelte -> src/lib/LineRow.svelte",
            "src/lib/Cart.svelte -> src/lib/pricing.ts",
            "src/lib/Cart.svelte -> src/lib/types.ts",
            "src/lib/LineRow.svelte -> src/lib/pricing.ts",
            "src/lib/LineRow.svelte -> src/lib/types.ts",
            "src/lib/pricing.ts -> src/lib/types.ts",
        ],
        &["Order uses Line"],
        &[],
    );
    assert!(drawn.maps.contains("components"), "{}", drawn.said());
}

#[test]
fn every_graph_of_an_astro_project() {
    let drawn = drawn(
        "everylang-astro",
        &[
            (
                "package.json",
                "{\n  \"name\": \"shop\",\n  \"dependencies\": { \"astro\": \"^4.0.0\" }\n}\n",
            ),
            (
                "src/pages/index.astro",
                r#"---
import Base from "../layouts/Base.astro";
import Cart from "../components/Cart.astro";
import type { Order } from "../types";

const order: Order = { lines: [{ id: "a", cents: 300 }] };
---

<Base title="Shop">
  <Cart order={order} />
</Base>
"#,
            ),
            (
                "src/layouts/Base.astro",
                r#"---
interface Props {
  title: string;
}

const { title } = Astro.props;
---

<html lang="en">
  <head><title>{title}</title></head>
  <body><slot /></body>
</html>
"#,
            ),
            (
                "src/components/Cart.astro",
                r#"---
import { formatCents, totalOf } from "../lib/pricing";
import type { Order } from "../types";

interface Props {
  order: Order;
}

const { order } = Astro.props;
const total = totalOf(order);
---

<ul>
  {order.lines.map((line) => <li>{formatCents(line.cents)}</li>)}
  <li>{formatCents(total)}</li>
</ul>
"#,
            ),
            (
                "src/lib/pricing.ts",
                r#"import type { Order } from "../types";

export function totalOf(order: Order): number {
  return withTax(order.lines.reduce((sum, line) => sum + line.cents, 0));
}

function withTax(cents: number): number {
  return cents + Math.floor(cents / 10);
}

export function formatCents(cents: number): string {
  return (cents / 100).toFixed(2);
}
"#,
            ),
            (
                "src/types.ts",
                "export interface Line {\n  id: string;\n  cents: number;\n}\n\nexport interface Order {\n  lines: Line[];\n}\n",
            ),
        ],
    );
    drawn.has(
        &["totalOf -> withTax"],
        &[
            "src/pages/index.astro -> src/layouts/Base.astro",
            "src/pages/index.astro -> src/components/Cart.astro",
            "src/pages/index.astro -> src/types.ts",
            "src/components/Cart.astro -> src/lib/pricing.ts",
            "src/components/Cart.astro -> src/types.ts",
            "src/lib/pricing.ts -> src/types.ts",
        ],
        &["Order uses Line"],
        &[],
    );
    assert!(drawn.maps.contains("components"), "{}", drawn.said());
}

/// A LaTeX document: what its sections and statements refer to, across the
/// files it takes in, its own style's commands and its bibliography.
#[test]
fn every_graph_of_a_latex_project() {
    let drawn = drawn(
        "everylang-latex",
        &[
            (
                "main.tex",
                r"\documentclass[11pt]{article}
\usepackage{amsmath}
\usepackage{shop}
\graphicspath{{figures/}}

\title{On Norms}

\begin{document}
\maketitle

\section{Introduction}\label{sec:intro}
We prove \cref{thm:main} after \cite{knuth84}, as \cref{fig:plot} shows.

\input{sections/proofs}

\bibliographystyle{plain}
\bibliography{refs}
\end{document}
",
            ),
            (
                "sections/proofs.tex",
                r"\section{Proofs}

\begin{definition}[Norm]\label{def:norm}
A \emph{norm} is a map \(\norm{\cdot} \colon V \to \mathbb{R}\).
\end{definition}

\begin{theorem}[Triangle]\label{thm:main}
For a norm as in \cref{def:norm},
\begin{equation}\label{eq:tri}
  \norm{x + y} \le \norm{x} + \norm{y}.
\end{equation}
\end{theorem}

\begin{proof}
See \eqref{eq:tri} and \cref{sec:intro}.
\end{proof}

\begin{figure}
  \includegraphics{plot}
  \caption{The plot}\label{fig:plot}
\end{figure}
",
            ),
            (
                "shop.sty",
                r"\ProvidesPackage{shop}
\RequirePackage{amsthm}
\RequirePackage{cleveref}
\newtheorem{theorem}{Theorem}
\newtheorem{definition}{Definition}
\newcommand{\abs}[1]{\left\lvert #1 \right\rvert}
\newcommand{\norm}[1]{%
  \abs{\abs{#1}}%
}
",
            ),
            (
                "refs.bib",
                "@book{knuth84,\n  author = {Donald E. Knuth},\n  title = {The {\\TeX}book},\n  year = {1984},\n}\n",
            ),
            ("figures/plot.pdf", "%PDF-1.4\n"),
        ],
    );
    drawn.has(
        &[
            "Introduction -> Triangle",
            "Introduction -> knuth84",
            "Introduction -> The plot",
            "Triangle -> Norm",
        ],
        &[
            "main.tex -> shop.sty",
            "main.tex -> sections/proofs.tex",
            "main.tex -> refs.bib",
        ],
        &[],
        &["Norm -> Triangle", "sections/proofs.tex -> main.tex"],
    );
    for package in ["amsmath", "amsthm", "cleveref"] {
        assert!(drawn.external.contains(package), "{}", drawn.said());
    }
}

/// A Typst document: the same, with its own functions.
#[test]
fn every_graph_of_a_typst_project() {
    let drawn = drawn(
        "everylang-typst",
        &[
            (
                "main.typ",
                r#"#import "lib.typ": report, theorem
#import "@preview/cetz:0.3.4": canvas
#show: report.with(title: [On Norms])

= Introduction <intro>
We prove @main after @knuth84, as @plot shows.

#include "proofs.typ"

#bibliography("refs.bib")
"#,
            ),
            (
                "proofs.typ",
                r#"#import "lib.typ": theorem, definition

= Proofs

#definition[A norm is a map $norm(dot) : V -> RR$.] <norm>

#theorem[For a norm as in @norm, $ norm(x + y) <= norm(x) + norm(y). $ <tri>] <main>

By @tri and @intro.

#figure(image("plot.svg"), caption: [The plot]) <plot>
"#,
            ),
            (
                "lib.typ",
                r#"#let boxed(body) = block(
  inset: 8pt,
  body,
)

#let theorem(body) = {
  boxed[*Theorem.* #body]
}

#let definition(body) = {
  boxed[*Definition.* #body]
}

#let report(title: none, body) = {
  align(center, title)
  body
}
"#,
            ),
            (
                "refs.bib",
                "@book{knuth84,\n  author = {Donald E. Knuth},\n  title = {The TeXbook},\n  year = {1984},\n}\n",
            ),
            ("plot.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n"),
        ],
    );
    drawn.has(
        &[
            "Introduction -> main",
            "Introduction -> knuth84",
            "Introduction -> The plot",
            "main -> norm",
            "theorem -> boxed",
            "definition -> boxed",
        ],
        &[
            "main.typ -> lib.typ",
            "main.typ -> proofs.typ",
            "main.typ -> refs.bib",
            "proofs.typ -> lib.typ",
        ],
        &[],
        &["boxed -> theorem", "Introduction -> tri"],
    );
}

#[test]
fn every_graph_of_a_web_page_and_its_styles() {
    let drawn = drawn(
        "everylang-web",
        &[
            (
                "index.html",
                r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <link rel="stylesheet" href="css/site.css" />
    <script type="module" src="./js/app.js"></script>
  </head>
  <body>
    <a href="about.html">About</a>
  </body>
</html>
"#,
            ),
            (
                "about.html",
                "<!doctype html>\n<html><body>About</body></html>\n",
            ),
            (
                "css/site.css",
                "@import url(\"theme.css\");\n@import \"https://fonts.example.com/inter.css\";\n\nbody {\n  color: var(--ink);\n}\n",
            ),
            ("css/theme.css", ":root {\n  --ink: #222;\n}\n"),
            (
                "js/app.js",
                "import { total } from \"./cart.js\";\n\nfunction start() {\n  document.title = String(total([300]));\n}\n\nstart();\n",
            ),
            (
                "js/cart.js",
                "export function total(lines) {\n  return lines.reduce((a, b) => a + b, 0);\n}\n",
            ),
            (
                "styles/main.scss",
                "@use \"vars\";\n@use \"./mixins\" as m;\n@import \"../css/theme\";\n\nbody {\n  color: vars.$ink;\n  @include m.rounded;\n}\n",
            ),
            ("styles/_vars.scss", "$ink: #222;\n"),
            (
                "styles/_mixins.scss",
                "@mixin rounded {\n  border-radius: 4px;\n}\n",
            ),
            (
                "less/main.less",
                "@import \"vars\";\n@import (reference) \"mixins.less\";\n\nbody {\n  color: @ink;\n}\n",
            ),
            ("less/vars.less", "@ink: #222;\n"),
            (
                "less/mixins.less",
                ".rounded() {\n  border-radius: 4px;\n}\n",
            ),
        ],
    );
    drawn.has(
        &["start -> total"],
        &[
            "index.html -> css/site.css",
            "index.html -> js/app.js",
            "css/site.css -> css/theme.css",
            "js/app.js -> js/cart.js",
            "styles/main.scss -> styles/_vars.scss",
            "styles/main.scss -> styles/_mixins.scss",
            "styles/main.scss -> css/theme.css",
            "less/main.less -> less/vars.less",
            "less/main.less -> less/mixins.less",
        ],
        &[],
        &[],
    );
}

#[test]
#[ignore = "a look at what the API index says of a file (APIDOC_LANG, APIDOC_FILE)"]
fn probe_the_api_index_of_a_file() {
    let (Ok(lang), Ok(file)) = (std::env::var("APIDOC_LANG"), std::env::var("APIDOC_FILE")) else {
        return;
    };
    let source = std::fs::read_to_string(file).unwrap();
    fn show(items: &[clew_protocol::DocItem], depth: usize) {
        for item in items {
            println!(
                "{}{} [{}] line {} sig {:?} refs {:?}",
                "  ".repeat(depth),
                item.name,
                item.kind,
                item.line,
                item.signature,
                item.refs
            );
            show(&item.children, depth + 1);
        }
    }
    show(&clew_core::apidoc::build_file(&source, &lang), 0);
}

/// A real folder's graphs, said in numbers — how much of what its files
/// import is found, what is left unresolved, how long the graphs take —
/// with a sample of each to read (SWEEP_DIR). The folder is read where it
/// is, as the app reads it; with SWEEP_EXT (`rb,sh`) only the files of
/// those extensions are, copied to a folder of the test's (and nothing
/// under `vendor`, `node_modules` or a build folder).
#[test]
#[ignore = "a sweep of a real folder's graphs (SWEEP_DIR, SWEEP_EXT)"]
fn sweep_a_real_folder() {
    let Ok(dir) = std::env::var("SWEEP_DIR") else {
        return;
    };
    let wanted: Option<Vec<String>> = std::env::var("SWEEP_EXT")
        .ok()
        .map(|e| e.split(',').map(str::to_string).collect());
    let root = Path::new(&dir);
    let sample = |what: &str, set: &BTreeSet<String>| {
        let step = (set.len() / 60).max(1);
        for line in set.iter().step_by(step).take(60) {
            println!("  {what} {line}");
        }
    };
    let said = |files: usize, drawn: &Drawn, started: std::time::Instant| {
        println!("files {files} in {:?}", started.elapsed());
        println!(
            "calls {} imports {} external {} unresolved {} types {} maps {:?}",
            drawn.calls.len(),
            drawn.imports.len(),
            drawn.external.len(),
            drawn.unresolved.len(),
            drawn.types.len(),
            drawn.maps
        );
        for line in &drawn.unresolved {
            println!("  unresolved {line}");
        }
        sample("external", &drawn.external);
        sample("import", &drawn.imports);
        sample("call", &drawn.calls);
        sample("type", &drawn.types);
    };
    if wanted.is_none() {
        let started = std::time::Instant::now();
        let drawn = drawn_in_place("sweep", root);
        said(0, &drawn, started);
        return;
    }
    let mut files: Vec<(String, String)> = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                let skipped = name.starts_with('.')
                    || matches!(
                        name.as_str(),
                        "vendor" | "node_modules" | "target" | "build" | "dist"
                    );
                if !skipped {
                    stack.push(path);
                }
            } else if kind.is_file() && clew_core::highlight::detect(&path).is_some() {
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if wanted.as_ref().is_some_and(|w| !w.iter().any(|e| e == ext)) {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                if text.len() > 400_000 {
                    continue;
                }
                let rel = path.strip_prefix(root).unwrap().to_string_lossy();
                files.push((rel.into_owned(), text));
            }
        }
    }
    files.sort();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(rel, text)| (rel.as_str(), text.as_str()))
        .collect();
    let started = std::time::Instant::now();
    let drawn = drawn("sweep", &refs);
    said(files.len(), &drawn, started);
}
