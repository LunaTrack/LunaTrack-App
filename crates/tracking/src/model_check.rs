//! Checks on a model file before ONNX Runtime sees it.
//!
//! ONNX Runtime has no switch to turn external weights off. A file loaded from
//! memory is resolved against the working directory, and is only refused later,
//! and only on some graphs. So the file is read here first.
//!
//! An ONNX file is a protobuf message, and only the few fields that can lead to
//! a tensor are followed. Field numbers are from `onnx.proto3`.

use thiserror::Error;

/// Why a model file was refused.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ModelCheckError {
    #[error("this model keeps its weights in a separate file, which isn't supported")]
    ExternalData,

    #[error("this file isn't a valid ONNX model")]
    Malformed,
}

/// Subgraphs nest, and recursion must not overflow the stack on a crafted file:
/// that aborts the app. Real models have a few levels.
const MAX_DEPTH: usize = 32;

/// The protobuf messages that can lead to a tensor.
#[derive(Clone, Copy)]
enum Message {
    Model,
    Graph,
    Function,
    Node,
    Attribute,
    Tensor,
    SparseTensor,
}

impl Message {
    /// What a length-delimited field of this message holds, if we follow it.
    fn child(self, field: u64) -> Option<Message> {
        match (self, field) {
            (Self::Model, 7) => Some(Self::Graph),
            (Self::Model, 25) => Some(Self::Function),

            (Self::Graph, 1) | (Self::Function, 7) => Some(Self::Node),
            (Self::Graph, 5) => Some(Self::Tensor),
            (Self::Graph, 15) => Some(Self::SparseTensor),

            (Self::Node, 5) => Some(Self::Attribute),

            (Self::Attribute, 5 | 10) => Some(Self::Tensor),
            (Self::Attribute, 6 | 11) => Some(Self::Graph),
            (Self::Attribute, 22 | 23) => Some(Self::SparseTensor),

            (Self::SparseTensor, 1 | 2) => Some(Self::Tensor),

            _ => None,
        }
    }
}

/// `TensorProto.external_data`: where the weights are.
const TENSOR_EXTERNAL_DATA: u64 = 13;

/// `TensorProto.data_location`: `EXTERNAL` is 1.
const TENSOR_DATA_LOCATION: u64 = 14;

/// Refuses a file that isn't a protobuf message or has a tensor stored elsewhere.
pub fn check_model(model: &[u8]) -> Result<(), ModelCheckError> {
    scan(model, Message::Model, 0)
}

/// Walks one message.
fn scan(mut bytes: &[u8], message: Message, depth: usize) -> Result<(), ModelCheckError> {
    if depth > MAX_DEPTH {
        return Err(ModelCheckError::Malformed);
    }

    while !bytes.is_empty() {
        let key = read_varint(&mut bytes)?;
        let (field, wire_type) = (key >> 3, key & 7);

        match wire_type {
            // A varint, the only form `data_location` comes in.
            0 => {
                let value = read_varint(&mut bytes)?;

                if matches!(message, Message::Tensor) && field == TENSOR_DATA_LOCATION && value == 1
                {
                    return Err(ModelCheckError::ExternalData);
                }
            }

            // Fixed 64 and 32 bits.
            1 => bytes = bytes.get(8..).ok_or(ModelCheckError::Malformed)?,
            5 => bytes = bytes.get(4..).ok_or(ModelCheckError::Malformed)?,

            // Length-delimited: a message, a string or packed numbers.
            2 => {
                let len = usize::try_from(read_varint(&mut bytes)?)
                    .map_err(|_| ModelCheckError::Malformed)?;
                if len > bytes.len() {
                    return Err(ModelCheckError::Malformed);
                }
                let (body, rest) = bytes.split_at(len);
                bytes = rest;

                if matches!(message, Message::Tensor) && field == TENSOR_EXTERNAL_DATA {
                    return Err(ModelCheckError::ExternalData);
                }
                if let Some(child) = message.child(field) {
                    scan(body, child, depth + 1)?;
                }
            }

            // Groups are long gone from protobuf, and ONNX never used them.
            _ => return Err(ModelCheckError::Malformed),
        }
    }

    Ok(())
}

/// Reads a protobuf varint from the front of `bytes`.
fn read_varint(bytes: &mut &[u8]) -> Result<u64, ModelCheckError> {
    let mut value = 0_u64;

    // A u64 takes at most 10 bytes of 7 bits each.
    for index in 0..10 {
        let (&byte, rest) = bytes.split_first().ok_or(ModelCheckError::Malformed)?;
        *bytes = rest;

        value |= u64::from(byte & 0x7F) << (index * 7);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }

    Err(ModelCheckError::Malformed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encodes a length-delimited field.
    fn field(number: u8, body: &[u8]) -> Vec<u8> {
        assert!(body.len() < 128, "tests only use one-byte lengths");
        assert!(number < 16, "tests only use one-byte keys");

        let mut out = vec![(number << 3) | 2, body.len() as u8];
        out.extend_from_slice(body);

        out
    }

    // Field 14 with value 1 marks a tensor as stored elsewhere, in the top graph.
    #[test]
    fn data_location_is_found() {
        let tensor = [(14 << 3), 1];
        let graph = field(5, &tensor);
        let model = field(7, &graph);

        assert_eq!(check_model(&model), Err(ModelCheckError::ExternalData));
    }

    // The same number outside a tensor means something else, and passes.
    #[test]
    fn same_field_number_elsewhere_passes() {
        let graph = [(14 << 3), 1];
        let model = field(7, &graph);

        assert_eq!(check_model(&model), Ok(()));
    }

    // A value of 0 is `DEFAULT`, stored in the file.
    #[test]
    fn default_data_location_passes() {
        let tensor = [(14 << 3), 0];
        let graph = field(5, &tensor);
        let model = field(7, &graph);

        assert_eq!(check_model(&model), Ok(()));
    }

    // A length running past the end must not read out of bounds.
    #[test]
    fn truncated_message_is_malformed() {
        assert_eq!(
            check_model(&[(7 << 3) | 2, 100, 1]),
            Err(ModelCheckError::Malformed)
        );
    }

    // Eleven continuation bytes can't be a u64.
    #[test]
    fn endless_varint_is_malformed() {
        assert_eq!(check_model(&[0xFF; 11]), Err(ModelCheckError::Malformed));
    }

    // A deep nest of subgraphs is refused, not recursed into until the stack ends.
    #[test]
    fn deep_nesting_is_refused() {
        // Built with real two-byte lengths, since each level outgrows one byte.
        let mut body = Vec::new();
        for level in 0..MAX_DEPTH * 3 {
            let number = if level % 3 == 0 {
                6_u64
            } else if level % 3 == 1 {
                5
            } else {
                1
            };
            let mut wrapped = Vec::new();

            write_varint(&mut wrapped, (number << 3) | 2);
            write_varint(&mut wrapped, body.len() as u64);
            wrapped.extend_from_slice(&body);

            body = wrapped;
        }
        let model = field_long(7, &body);

        assert_eq!(check_model(&model), Err(ModelCheckError::Malformed));
    }

    fn write_varint(out: &mut Vec<u8>, mut value: u64) {
        while value >= 0x80 {
            out.push((value as u8 & 0x7F) | 0x80);
            value >>= 7;
        }
        out.push(value as u8);
    }

    fn field_long(number: u64, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();

        write_varint(&mut out, (number << 3) | 2);
        write_varint(&mut out, body.len() as u64);
        out.extend_from_slice(body);

        out
    }
}
