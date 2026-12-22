//! JSON-RPC 2.0 帧编解码（LSP 的 `Content-Length` 头部传输）。

use std::io::{self, BufRead, Write};

use serde_json::Value;

/// 把消息编码为 LSP 帧（`Content-Length` 头 + JSON 体）。
pub fn encode_message(message: &Value) -> io::Result<Vec<u8>> {
    let body = serde_json::to_vec(message)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let mut frame = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    frame.extend_from_slice(&body);
    Ok(frame)
}

/// 从读取器读取一个完整的 LSP 消息体；EOF 返回 `Ok(None)`。
pub fn read_message(reader: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some(value) = trimmed.strip_prefix("Content-Length:") {
            content_length = value.trim().parse::<usize>().ok();
        }
        // 其它头部（Content-Type 等）忽略
    }
    let Some(length) = content_length else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "缺少 Content-Length 头",
        ));
    };
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    let value: Value = serde_json::from_slice(&body)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    Ok(Some(value))
}

/// 写入一个 LSP 帧并刷新。
pub fn write_message(writer: &mut impl Write, message: &Value) -> io::Result<()> {
    let frame = encode_message(message)?;
    writer.write_all(&frame)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::{encode_message, read_message};
    use serde_json::json;

    #[test]
    fn frames_round_trip_with_headers() {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
        let frame = encode_message(&message).unwrap();
        let text = String::from_utf8(frame.clone()).unwrap();
        let expected_len = serde_json::to_vec(&message).unwrap().len();
        assert!(text.starts_with(&format!("Content-Length: {expected_len}\r\n\r\n")));

        let mut cursor = std::io::Cursor::new(frame);
        let decoded = read_message(&mut cursor).unwrap().unwrap();
        assert_eq!(decoded, message);
    }

    #[test]
    fn reads_multiple_messages_and_eof() {
        let first = json!({"jsonrpc": "2.0", "id": 1, "result": null});
        let second = json!({"jsonrpc": "2.0", "method": "initialized", "params": {}});
        let mut data = encode_message(&first).unwrap();
        data.extend(encode_message(&second).unwrap());
        let mut cursor = std::io::Cursor::new(data);
        assert_eq!(read_message(&mut cursor).unwrap().unwrap(), first);
        assert_eq!(read_message(&mut cursor).unwrap().unwrap(), second);
        assert!(read_message(&mut cursor).unwrap().is_none());
    }
}
