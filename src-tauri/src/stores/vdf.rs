//! Leitor do formato de texto da Valve (`.vdf` e `.acf`): pares entre aspas e
//! blocos entre chaves.

#[derive(Debug, PartialEq)]
pub enum Value {
    Text(String),
    Block(Vec<(String, Value)>),
}

impl Value {
    /// A Steam mistura maiúsculas e minúsculas nas chaves.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries()
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Text(text) => Some(text),
            Value::Block(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, Value)] {
        match self {
            Value::Block(entries) => entries,
            Value::Text(_) => &[],
        }
    }
}

/// Arquivo cortado no meio devolve o que deu para ler.
pub fn parse(text: &str) -> Value {
    let mut stack: Vec<(String, Vec<(String, Value)>)> = vec![(String::new(), Vec::new())];
    let mut key: Option<String> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut word = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => word.push('\n'),
                            Some('t') => word.push('\t'),
                            Some(other) => word.push(other),
                            None => break,
                        },
                        _ => word.push(c),
                    }
                }
                match key.take() {
                    None => key = Some(word),
                    Some(name) => {
                        let (_, entries) = stack.last_mut().expect("a raiz nunca sai da pilha");
                        entries.push((name, Value::Text(word)));
                    }
                }
            }
            '{' => stack.push((key.take().unwrap_or_default(), Vec::new())),
            '}' if stack.len() > 1 => close(&mut stack),
            '/' => {
                // Comentário até o fim da linha.
                chars.by_ref().find(|c| *c == '\n');
            }
            _ => {}
        }
    }
    while stack.len() > 1 {
        close(&mut stack);
    }
    Value::Block(stack.pop().expect("a raiz nunca sai da pilha").1)
}

fn close(stack: &mut Vec<(String, Vec<(String, Value)>)>) {
    let (name, entries) = stack.pop().expect("bloco aberto");
    let (_, parent) = stack.last_mut().expect("a raiz nunca sai da pilha");
    parent.push((name, Value::Block(entries)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_blocks_escapes_and_truncated_files() {
        let text = "\"Raiz\"\n{ // nota \"x\"\n\t\"Path\"\t\t\"C:\\\\Jogos \\\"A\\\"\"\n\t\"b\" { \"c\" \"1\" }\n}\n";
        let file = parse(text);
        let root = file.get("raiz").unwrap();
        assert_eq!(root.text("path"), Some("C:\\Jogos \"A\""));
        assert_eq!(root.get("b").unwrap().text("C"), Some("1"));
        assert_eq!(root.text("b"), None);
        assert_eq!(
            parse("\"a\" { \"b\" \"1").get("a").unwrap().text("b"),
            Some("1")
        );
        assert!(parse("}}{").entries().len() <= 1);
    }
}
