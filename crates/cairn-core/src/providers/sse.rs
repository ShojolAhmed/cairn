//! Incremental Server-Sent Events parser.
//!
//! Network chunks can split anywhere — in the middle of an SSE line, between
//! `\r` and `\n`, or inside a multi-line `data:` field. This parser buffers raw
//! bytes and only emits complete events, so adapters never depend on chunk
//! boundaries.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Debug, Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    data_lines: Vec<String>,
    event_name: Option<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a raw network chunk and return every event completed by it.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buffer.extend_from_slice(chunk);
        self.drain_lines(false)
    }

    /// Flush any final line/event that was not terminated by a blank line.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut events = self.drain_lines(true);
        if !self.buffer.is_empty() {
            let line = std::mem::take(&mut self.buffer);
            let line = String::from_utf8_lossy(&line).into_owned();
            self.process_line(&line, &mut events);
        }
        self.dispatch(&mut events);
        events
    }

    fn drain_lines(&mut self, end_of_stream: bool) -> Vec<SseEvent> {
        let mut events = Vec::new();
        while let Some(pos) = self
            .buffer
            .iter()
            .position(|byte| *byte == b'\n' || *byte == b'\r')
        {
            let terminator = self.buffer[pos];
            let mut consume = pos + 1;
            if terminator == b'\r' {
                if pos + 1 < self.buffer.len() {
                    if self.buffer[pos + 1] == b'\n' {
                        consume += 1;
                    }
                } else if !end_of_stream {
                    // A trailing CR might be the first half of CRLF; wait for
                    // the next chunk instead of splitting the event early.
                    break;
                }
            }
            let line_bytes: Vec<u8> = self.buffer[..pos].to_vec();
            self.buffer.drain(..consume);
            let line = String::from_utf8_lossy(&line_bytes).into_owned();
            self.process_line(&line, &mut events);
        }
        events
    }

    fn process_line(&mut self, line: &str, events: &mut Vec<SseEvent>) {
        if line.is_empty() {
            self.dispatch(events);
            return;
        }
        if line.starts_with(':') {
            // Comment / keep-alive.
            return;
        }
        let (field, value) = match line.find(':') {
            Some(index) => {
                let value = &line[index + 1..];
                (&line[..index], value.strip_prefix(' ').unwrap_or(value))
            }
            None => (line, ""),
        };
        match field {
            "data" => self.data_lines.push(value.to_string()),
            "event" => self.event_name = Some(value.to_string()),
            // `id` and `retry` are irrelevant for one-shot chat streams.
            _ => {}
        }
    }

    fn dispatch(&mut self, events: &mut Vec<SseEvent>) {
        if self.data_lines.is_empty() {
            self.event_name = None;
            return;
        }
        let data = std::mem::take(&mut self.data_lines).join("\n");
        let event = self.event_name.take();
        events.push(SseEvent { event, data });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_split_across_arbitrary_chunks() {
        let mut parser = SseParser::new();
        let input = b"event: message\ndata: {\"a\":1}\n\ndata: second\n\n";
        let mut events = Vec::new();
        for byte in input.chunks(3) {
            events.extend(parser.feed(byte));
        }
        events.extend(parser.finish());
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].data, "{\"a\":1}");
        assert_eq!(events[1].event, None);
        assert_eq!(events[1].data, "second");
    }

    #[test]
    fn handles_crlf_comments_and_multiline_data() {
        let mut parser = SseParser::new();
        // Split between CR and LF to exercise the pending-CRLF branch.
        let events = {
            let mut out = parser.feed(b": keep-alive\r");
            out.extend(parser.feed(b"\ndata: line one\r\ndata: line two\r\n\r\n"));
            out
        };
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "line one\nline two");
        assert_eq!(parser.finish(), vec![]);
    }

    #[test]
    fn flushes_unterminated_final_event() {
        let mut parser = SseParser::new();
        let events = parser.feed(b"data: tail-without-blank-line");
        assert!(events.is_empty());
        let tail = parser.finish();
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].data, "tail-without-blank-line");
    }

    #[test]
    fn supports_utf8_split_across_chunks() {
        let mut parser = SseParser::new();
        let bytes = "data: héllo →\n\n".as_bytes();
        // Split inside the multi-byte arrow sequence.
        let split = bytes.len() - 4;
        let mut events = parser.feed(&bytes[..split]);
        events.extend(parser.feed(&bytes[split..]));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "héllo →");
    }
}
