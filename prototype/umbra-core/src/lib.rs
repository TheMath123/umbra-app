//! Núcleo de edição do Umbra, independente de framework de UI: buffer
//! (rope), seleção, undo/redo, composição de texto (teclas mortas / IME) e
//! quebra de linha visual. A casca de UI só traduz eventos em chamadas aqui.

mod buffer;
pub mod layout;

pub use buffer::{Buffer, Selection};
