`ort` is a tiny CLI for openrouter.ai. It sends a prompt to an AI and displays the result.

It is an opinionated, cross-platform stable Rust binary. It uses the standard library, rustls, and the platform certificate store. Prioritize high performance and straightforward portable code.

It has two commands:
- Prompt: `ort -m <model-id> "The prompt"`. Default mode.
- List: `ort list` to show available models.

After completing a change, always call these in order:
- `cargo fmt`
- `cargo clippy`
- `cargo test`
