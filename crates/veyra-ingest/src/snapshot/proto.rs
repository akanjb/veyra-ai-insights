//! SQL functions that pick single fields out of protobuf messages, as `json_extract` does
//! for JSON: `proto_int(message, path)` and `proto_text(message, path)`.
//!
//! A path is the field numbers from the outermost message inwards, such as `1.4.2`. The
//! message is walked in place inside the snapshot, so a query takes the counts, ids and
//! names it asks for, and the prompts stored beside them never leave the database. A field
//! that is absent, of another type, or in a damaged message is NULL.

use rusqlite::Connection;
use rusqlite::functions::{Context, FunctionFlags};
use rusqlite::types::ValueRef;

/// The longest text returned. Ids, names and folders are shorter; a longer text means that
/// the field now holds something else.
const MAX_TEXT_BYTES: usize = 4_096;

/// Adds the functions to a connection.
pub fn register(connection: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    connection.create_scalar_function("proto_int", 2, flags, |context| {
        with_field(context, |field| match field {
            Field::Int(number) => i64::try_from(number).ok(),
            Field::Bytes(_) | Field::Fixed => None,
        })
    })?;
    connection.create_scalar_function("proto_text", 2, flags, |context| {
        with_field(context, |field| match field {
            Field::Bytes(bytes) if bytes.len() <= MAX_TEXT_BYTES => {
                std::str::from_utf8(bytes).ok().map(str::to_owned)
            }
            _ => None,
        })
    })
}

/// Applies `read` to the field that the function's arguments (message, path) name.
fn with_field<T>(
    context: &Context<'_>,
    read: impl Fn(Field<'_>) -> Option<T>,
) -> rusqlite::Result<Option<T>> {
    let ValueRef::Blob(message) = context.get_raw(0) else {
        return Ok(None);
    };
    let path = context
        .get::<String>(1)?
        .split('.')
        .map(str::parse)
        .collect::<Result<Vec<u64>, _>>()
        .map_err(|error| rusqlite::Error::UserFunctionError(Box::new(error)))?;
    Ok(find(message, &path).and_then(read))
}

/// The value of one protobuf field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field<'a> {
    Int(u64),
    /// A text, a nested message or other bytes; the format does not say which.
    Bytes(&'a [u8]),
    /// A number of fixed size, which no source uses for what Veyra reads.
    Fixed,
}

/// The first field at `path`.
fn find<'a>(message: &'a [u8], path: &[u64]) -> Option<Field<'a>> {
    let (&number, inner) = path.split_first()?;
    let mut rest = message;
    while !rest.is_empty() {
        let (found, field) = next_field(&mut rest)?;
        if found != number {
            continue;
        }
        match field {
            _ if inner.is_empty() => return Some(field),
            Field::Bytes(nested) => {
                if let Some(field) = find(nested, inner) {
                    return Some(field);
                }
            }
            Field::Int(_) | Field::Fixed => {}
        }
    }
    None
}

/// Takes the next field with its number off the front of `rest`; `None` when damaged.
fn next_field<'a>(rest: &mut &'a [u8]) -> Option<(u64, Field<'a>)> {
    let tag = varint(rest)?;
    let field = match tag & 7 {
        0 => Field::Int(varint(rest)?),
        1 => take(rest, 8).map(|_| Field::Fixed)?,
        2 => {
            let length = usize::try_from(varint(rest)?).ok()?;
            Field::Bytes(take(rest, length)?)
        }
        5 => take(rest, 4).map(|_| Field::Fixed)?,
        _ => return None,
    };
    Some((tag >> 3, field))
}

fn take<'a>(rest: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    let (taken, left) = rest.split_at_checked(length)?;
    *rest = left;
    Some(taken)
}

/// A number of up to 64 bits, seven per byte, the lowest first.
fn varint(rest: &mut &[u8]) -> Option<u64> {
    let mut value = 0_u64;
    for shift in (0..64).step_by(7) {
        let byte = take(rest, 1)?[0];
        let bits = u64::from(byte & 0x7f);
        // The tenth byte has room for one bit only.
        if shift == 63 && bits > 1 {
            return None;
        }
        value |= bits << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use veyra_testkit::Proto;

    use super::{Field, MAX_TEXT_BYTES, find, register};

    fn message() -> Vec<u8> {
        Proto::new()
            .text(2, "beside")
            .message(1, &Proto::new().text(7, "first of two"))
            .message(1, &Proto::new().int(4, 300).int(5, u64::MAX))
            .bytes()
    }

    #[test]
    fn finds_nested_fields_by_their_numbers() {
        let message = message();
        assert_eq!(find(&message, &[1, 4]), Some(Field::Int(300)));
        assert_eq!(find(&message, &[1, 5]), Some(Field::Int(u64::MAX)));
        assert_eq!(find(&message, &[2]), Some(Field::Bytes(b"beside")));
        for absent in [&[3][..], &[1, 9], &[1, 4, 1], &[]] {
            assert_eq!(find(&message, absent), None, "{absent:?}");
        }
    }

    #[test]
    fn passes_over_numbers_of_fixed_size() {
        // Field 1 as 8 bytes, field 2 as 4 bytes, field 3 = 5.
        let message = [9, 1, 2, 3, 4, 5, 6, 7, 8, 21, 1, 2, 3, 4, 24, 5];
        assert_eq!(find(&message, &[3]), Some(Field::Int(5)));
        assert_eq!(find(&message, &[1]), Some(Field::Fixed));
    }

    #[test]
    fn a_damaged_message_has_no_field_and_never_panics() {
        let message = message();
        for end in 0..message.len() {
            let _ = find(&message[..end], &[1, 5]);
        }
        // A length past the end, an endless number, one above 64 bits, an unknown type.
        let above_64_bits = [&[8][..], &[0xff; 9], &[2]].concat();
        for damaged in [&[10, 200][..], &[0xff; 12], &above_64_bits, &[11, 1]] {
            assert_eq!(find(damaged, &[1]), None, "{damaged:?}");
        }
    }

    #[test]
    fn sql_reads_numbers_and_short_texts_only() {
        let db = Connection::open_in_memory().unwrap();
        register(&db).unwrap();
        let long = "x".repeat(MAX_TEXT_BYTES + 1);
        let message = Proto::new()
            .int(1, 42)
            .int(2, u64::MAX)
            .text(3, "name")
            .text(4, &long)
            .bytes();
        let read = |sql: &str| {
            db.query_row(&format!("SELECT {sql}"), [&message], |row| {
                row.get::<_, rusqlite::types::Value>(0)
            })
            .unwrap()
        };
        assert_eq!(read("proto_int(?1, '1')"), 42.into());
        assert_eq!(read("proto_text(?1, '3')"), "name".to_owned().into());
        for null in [
            "proto_int(?1, '2')",
            "proto_int(?1, '3')",
            "proto_text(?1, '1')",
            "proto_text(?1, '4')",
            "proto_int(CAST(?1 AS TEXT), '1')",
        ] {
            assert_eq!(read(null), rusqlite::types::Value::Null, "{null}");
        }
    }
}
