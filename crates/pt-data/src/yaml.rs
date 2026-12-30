use super::Value;
use yaml_rust2::{
    Yaml,
    parser::{Event, Parser},
    scanner::{Scanner, TScalarStyle, TokenType},
};

// Keep aliases as references. Expanding them here could multiply both memory and rendered rows.
pub fn parse(source: &str) -> Result<Vec<Value>, String> {
    let mut parser = Parser::new_from_str(source);
    // Parser assigns increasing IDs. Scan only documents containing anchors for their spelling.
    let mut names = vec![String::new()];
    if source.contains('&') {
        names.extend(
            Scanner::new(source.chars()).filter_map(|token| match token.1 {
                TokenType::Anchor(name) => Some(name),
                _ => None,
            }),
        );
    }
    let mut documents = vec![];
    loop {
        let (event, _) = parser.next_token().map_err(|e| e.to_string())?;
        match event {
            Event::StreamStart | Event::DocumentStart | Event::DocumentEnd => (),
            Event::StreamEnd => return Ok(documents),
            _ => documents.push(read(&mut parser, &names, event, 0)?),
        }
    }
}

fn read(
    parser: &mut Parser<std::str::Chars<'_>>,
    names: &[String],
    event: Event,
    depth: usize,
) -> Result<Value, String> {
    if depth > 128 {
        return Err("YAML nesting exceeds 128 levels".into());
    }
    let (id, value) = match event {
        Event::SequenceStart(id, _) => {
            let mut list = vec![];
            loop {
                let event = parser.next_token().map_err(|e| e.to_string())?.0;
                if matches!(event, Event::SequenceEnd) {
                    break;
                }
                list.push(read(parser, names, event, depth + 1)?);
            }
            (id, Value::Array(list))
        }
        Event::MappingStart(id, _) => {
            let mut map = vec![];
            loop {
                let key = match parser.next_token().map_err(|e| e.to_string())?.0 {
                    Event::MappingEnd => break,
                    Event::Scalar(key, ..) => key,
                    Event::Alias(id) => format!("*{}", names[id]),
                    _ => return Err("Complex YAML mapping key".into()),
                };
                let event = parser.next_token().map_err(|e| e.to_string())?.0;
                map.push((key, read(parser, names, event, depth + 1)?));
            }
            (id, Value::Object(map))
        }
        Event::Scalar(s, style, id, tag) => {
            let value = if style == TScalarStyle::Plain && tag.is_none_or(|tag| tag.suffix != "str")
            {
                match Yaml::from_str(&s) {
                    Yaml::Null => Value::Null,
                    Yaml::Boolean(b) => Value::Bool(b),
                    Yaml::Real(_) | Yaml::Integer(_) => Value::Number(s),
                    _ => Value::Text(s),
                }
            } else {
                Value::Text(s)
            };
            (id, value)
        }
        Event::Alias(id) => return Ok(Value::Alias(names[id].clone())),
        _ => return Err("Expected YAML value".into()),
    };
    Ok(if id == 0 {
        value
    } else {
        Value::Anchor(names[id].clone(), Box::new(value))
    })
}
