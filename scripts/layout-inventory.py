"""Inventory UI construction sites, including dynamic families and feature-gated code.
Run from repository root with uv run --with tree-sitter --with tree-sitter-rust --with tree-sitter-javascript --with tree-sitter-typescript scripts/layout-inventory.py
"""

import csv
import re
import sys
from html.parser import HTMLParser
from pathlib import Path

import tree_sitter_javascript
import tree_sitter_rust
import tree_sitter_typescript
from tree_sitter import Language, Parser

out = csv.writer(sys.stdout, lineterminator="\n")
out.writerow(
    [
        "mode",
        "platform",
        "file",
        "line",
        "handler",
        "control",
        "expression",
        "conditions",
        "check",
    ]
)
rust = Parser(Language(tree_sitter_rust.language()))
js = Parser(Language(tree_sitter_javascript.language()))
tsx = Parser(Language(tree_sitter_typescript.language_tsx()))
controls = {
    "button",
    "small_button",
    "link",
    "hyperlink",
    "hyperlink_to",
    "selectable_label",
    "radio_value",
    "radio",
    "checkbox",
    "toggle_value",
    "color_edit_button_srgba",
    "menu_button",
    "context_menu",
    "add",
    "add_sized",
    "interact",
    "allocate_exact_size",
    "allocate_response",
    "allocate_rect",
    "text_edit_singleline",
    "text_edit_multiline",
    "named",
    "named_hint",
    "named_toggle",
    "named_toggle_hint",
    "record_target",
    "key",
    "key_with_hint",
    "tab",
    "shortcut",
    "choice",
    "select",
    "chip",
    "segment",
    "entry",
    "action",
    "row",
    "field",
    "slider",
    "plot",
    "graph",
    "chart",
    "add_enabled",
    "add_enabled_ui",
    "collapsing",
    "image",
    "combo",
    "add_entry",
    "icon_button",
    "push_entry",
    "selectable_value",
    "drag_angle",
    "selectable_link",
    "on",
    "addEventListener",
    "plain",
    "consume_key",
    "key_pressed",
    "shortcut_key",
}


def emit(line, handler, kind, expr, cfg=""):
    platform = "web" if path.suffix in (".js", ".mjs", ".html", ".tsx") else "shared"
    if mode == "Native broadcast":
        platform = "native"
    if path.suffix == ".kt":
        platform = "Android"
    if 'target_arch = "wasm32"' in cfg:
        platform = "native" if "not(" in cfg else "web"
    if mode in ("Radar", "Phone", "Mobile", "Field"):
        cfg += " lightweight-viewer"
    if mode == "3D":
        cfg += " storm-volume (integrated viewer)"
    out.writerow(
        [
            mode,
            platform,
            path,
            line,
            handler or path.stem,
            kind,
            " ".join(expr.split())[:145],
            cfg.strip(),
            check,
        ]
    )


def visit(node, owner="", cfg="", pending=""):
    if node.type in (
        "function_item",
        "function_declaration",
        "method_definition",
        "function_expression",
        "arrow_function",
    ):
        name = node.child_by_field_name("name")
        if name:
            owner = name.text.decode()
        if owner.startswith("test_") or re.search(r"\btest\b", pending):
            return
    if node.type in ("jsx_opening_element", "jsx_self_closing_element"):
        name = node.child_by_field_name("name")
        tag = name.text.decode() if name else ""  # JSX fragments have no tag name.
        if tag in ("input", "textarea", "select", "button", "Slider"):
            emit(node.start_point.row + 1, owner, tag, node.text.decode())
    if node.type == "call_expression":
        callee = node.child_by_field_name("function")
        if callee:
            word = callee.text.decode().split(".")[-1].split("::")[-1]
            if (word == "add" and path.suffix != ".rs") or (
                word == "plain" and path.name != "hotkeys.rs"
            ):
                return
            if (
                (word == "push" and path.name == "registry.rs")
                or word in controls
                or re.search(
                    r"(Button|Window|Modal|Area|ComboBox|Slider|DragValue|TextEdit|Plot|Popup|SidePanel|TopBottomPanel)::(new|from_\w+)$",
                    callee.text.decode(),
                )
            ):
                emit(node.start_point.row + 1, owner, word, node.text.decode(), cfg)
    if (
        node.type == "struct_expression"
        and path.name == "hotkeys.rs"
        and owner == "defaults"
        and node.text.startswith(b"Binding")
    ):
        emit(node.start_point.row + 1, owner, "binding", node.text.decode(), cfg)
    if node.type == "assignment_expression" and re.search(
        rb"\.on(click|change|input|key\w+|pointer\w+)\s*=", node.text[:100]
    ):
        emit(node.start_point.row + 1, owner, "event", node.text.decode())
    attr = ""
    for child in node.named_children:
        if child.type == "attribute_item":
            if b"cfg" in child.text or b"test" in child.text:
                attr += child.text.decode()
            continue
        if child.type != "line_comment":
            if not re.search(r"#\[(cfg\(test\)|test)\]", attr):
                visit(child, owner, cfg + attr, attr)
            attr = ""


class Tags(HTMLParser):
    def handle_starttag(self, tag, attrs):
        if tag in (
            "button",
            "select",
            "input",
            "textarea",
            "a",
            "canvas",
            "summary",
            "dialog",
            "video",
        ) or "role" in dict(attrs):
            emit(self.getpos()[0], dict(attrs).get("id"), tag, self.get_starttag_text())


for folder, patterns in [
    ("crates/hookecho/src", ["**/*.rs"]),
    ("scripts/broadcast", ["*.html", "*.mjs", "ui/*.tsx"]),
    ("scripts/web/volume-preview", ["*.html", "*.mjs"]),
    ("web", ["*.src.html", "*.js", "program*.html", "lite/*.src.html", "lite/*.js"]),
]:
    for path in sorted(p for pattern in patterns for p in Path(folder).glob(pattern)):
        if not path.is_file() or any(
            v in path.name for v in ("test.", "check.", "smoke.", "bench.", "build.")
        ):
            continue
        mode, check = next(
            (
                (name, test)
                for key, name, test in [
                    ("web/lite/", "Lite", "smoke-lite"),
                    ("app/broadcast.rs", "Native broadcast", "broadcast_mode"),
                    ("src/director", "Native broadcast", "broadcast_mode"),
                    ("scripts/broadcast/direct.mjs", "Broadcast", "broadcast/layout-check"),
                    ("scripts/broadcast/layout.mjs", "Broadcast", "broadcast/layout-check"),
                    ("volume-preview/layout.mjs", "3D", "volume-preview/smoke"),
                    ("lean_chrome/toolbar/editor.rs", "Radar", "layout-rollout"),
                    ("lean_chrome/touch.rs", "Touch", "layout-touch"),
                    ("lean_chrome/library", "Radar", "tool-library"),
                    ("lean_chrome/layout/", "Radar", "layout-panes"),
                    ("scripts/broadcast", "Broadcast", "broadcast/presenter-check"),
                    ("volume-preview", "3D", "volume-preview/smoke"),
                    ("phone", "Phone", "workspace-setup"),
                    ("mobile", "Mobile", "usability"),
                    ("field/", "Field", "compass"),
                    ("analysis", "Analysis", "velocity-comparison"),
                    ("national", "National", "workflow-upgrades"),
                    ("lean_warning", "Warnings", "alert-loading"),
                    ("lean_chrome/layout.rs", "Radar", "layout-pilot"),
                    ("lean_chrome", "Radar", "workspace-setup"),
                    ("weather_layers", "Layers", "model-layers"),
                    ("web/", "Web shell", "offline-shell"),
                ]
                if key in str(path)
            ),
            ("Shared / desktop", "manual + cargo test"),
        )
        if path.suffix == ".html":
            Tags().feed(path.read_text())
        else:
            parser = {".rs": rust, ".tsx": tsx}.get(path.suffix, js)
            visit(parser.parse(path.read_bytes()).root_node)

mode, check = "Android host", "DeviceSmokeTest"
for path in sorted(Path("android/app/src/main/kotlin").rglob("*.kt")):
    owner = path.stem
    for n, line in enumerate(path.read_text().splitlines(), 1):
        fun = re.search(r"fun (\w+)\(", line)
        if fun:
            owner = fun[1]
        if re.search(
            r"setOnClickPendingIntent|clickable\(|fun onClick\(|fun handleOnBackPressed|set(Negative|Positive)Button",
            line,
        ):
            emit(n, owner, "host action", line)

# Bindings within vec! are an opaque token tree in the Rust grammar.
mode, check = "Shared / desktop", "hotkeys::tests"
path = Path("crates/hookecho/src/hotkeys.rs")
source = path.read_text().split("pub(crate) fn active")[0]
for match in re.finditer(
    r"plain\(\s*K::\w+,\s*A::[^\n]+?(?:\n\s*)?\),(?=\s*\n)", source, re.DOTALL
):
    emit(source.count("\n", 0, match.start()) + 1, "defaults", "hotkey", match[0])
for match in re.finditer(
    r"Binding \{\s*shortcut: egui::KeyboardShortcut::new\(egui::Modifiers::COMMAND.*?\}",
    source,
    re.DOTALL,
):
    emit(source.count("\n", 0, match.start()) + 1, "defaults", "hotkey", match[0])
