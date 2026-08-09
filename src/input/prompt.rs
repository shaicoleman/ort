//! ort: Open Router CLI
//! https://github.com/grahamking/ort
//!
//! MIT License
//! Copyright (c) 2025, 2026 Graham King

use core::borrow::Borrow;
use core::cmp::max;
use core::net::{IpAddr, Ipv4Addr, SocketAddr};

extern crate alloc;
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::chunked;
use crate::cli::Env;
use crate::common::buf_read::OrtBufReader;
use crate::common::data::{Tool, ToolCall};
use crate::common::error::Context;
use crate::output::logger::Logger;
use std::sync::mpsc;
use std::thread;

use crate::ChatCompletionsResponse;
use crate::Message;
use crate::OrtResult;
use crate::build_body;
use crate::common::config::Cfg;
use crate::common::error::{ort_err, ort_error};
use crate::common::io::{ReadLine, Write};
use crate::common::resolver;
use crate::common::stats::{self, Stats};
use crate::common::time;
use crate::common::utils;
use crate::http::{self, ContentLengthReader};
use crate::input::args::PromptOpts;
use crate::output::last_writer::LastWriter;
use crate::output::writer::{CollectedWriter, ConsoleWriter, FileWriter};
use crate::output::{OutputWriter, last_writer};
use crate::{ErrorKind, LastData};
use crate::{Response, ThinkEvent};

/// Same size as input/list.rs but likely could be much smaller
/// Same size means the generic is shared, smaller code.
const MAX_CHUNK_SIZE: usize = 128 * 1024;

#[allow(clippy::too_many_arguments)]
pub fn run<W: Write + Send>(
    api_key: &str,
    cfg: &Cfg,
    env: &Env,
    messages: Vec<Message>,
    is_pipe_output: bool, // Are we redirecting stdout?
    w_core: &mut W,
) -> OrtResult<()> {
    let mut output_writer: Box<dyn OutputWriter> = if is_pipe_output {
        Box::new(FileWriter::new(w_core, cfg.show_reasoning, cfg.quiet))
    } else {
        Box::new(ConsoleWriter::new(w_core, cfg.show_reasoning, cfg.quiet))
    };

    let mut last_writer = if !cfg.is_private {
        // Save the config so we use the same next time
        Some(LastWriter::new(messages.clone(), env, cfg)?)
    } else {
        None
    };

    let mut active_prompt = ActivePrompt::new(api_key.to_string(), cfg, messages, vec![], 0, env)?;
    active_prompt.start()?;

    loop {
        match active_prompt.next() {
            Ok(None) => {
                break;
            }
            Ok(Some(out)) => {
                for event in out {
                    output_writer.write(event.clone())?;
                    if let Some(lw) = last_writer.as_mut() {
                        lw.write(event)?;
                    }
                }
            }
            Err(err) => {
                // TODO? 429 is useful to know about
                // let err_str = err.as_string();
                // if err_str.contains("429 Too Many Requests") {
                utils::print_string(c"active_prompt.next: ", &err.as_string());
            }
        }
    }

    // Clean finish, send stats
    let stats = active_prompt.stop();
    output_writer.write(Response::Stats(stats.clone()))?;
    output_writer.stop(true)?; // prints stats
    // Finalize JSON
    if let Some(lw) = last_writer.as_mut() {
        // Last writer needs the provider from Stats so we can use the same one next time
        lw.write(Response::Stats(stats))?;
        lw.stop(true)?;
    }

    Ok(())
}

pub(in crate::input) fn load_last_data(env: &Env) -> OrtResult<LastData> {
    let last_file_path = last_writer::last_data_file(env)?;
    match utils::filename_read_to_string(&last_file_path) {
        Ok(hist_str) => LastData::from_json(&hist_str).map_err(|err| {
            let msg = last_file_path + " - " + err.borrow();
            ort_err(ErrorKind::HistoryParseFailed, msg.into())
        }),
        Err("NOT FOUND") => Err(ort_err(
            ErrorKind::HistoryMissing,
            (last_file_path + " not found. No last conversation, cannot continue").into(),
        )),
        Err(err) => {
            let msg = last_file_path + " read error on last conversation file -" + err;
            Err(ort_err(ErrorKind::HistoryReadFailed, msg.into()))
        }
    }
}

/// The `-c` continue operation. Load the most recent conversation for this
/// pane to populate the context, then run with the new prompt.
pub fn run_continue<W: Write + Send>(
    api_key: &str,
    cfg: &Cfg,
    env: &Env,
    new_prompt: String,
    is_pipe_output: bool,
    w: &mut W,
) -> OrtResult<()> {
    let mut last = load_last_data(env)?;
    last.messages.push(crate::Message::user(new_prompt));

    run(api_key, cfg, env, last.messages, is_pipe_output, w)
}

pub fn run_multi<W: Write + Send>(
    api_key: &str,
    cfg: &Cfg,
    env: &Env,
    opts: PromptOpts,
    messages: Vec<crate::Message>,
    w: &mut W,
) -> OrtResult<()> {
    let num_models = opts.models.len();
    let mut msg = String::with_capacity(32);
    msg.push_str("Calling ");
    msg.push_str(&utils::num_to_string(num_models));
    msg.push_str(" models...\r");
    let _ = w.write(msg.as_bytes());
    let _ = w.flush();

    let (tx, rx) = mpsc::channel();
    let mut handles = Vec::with_capacity(num_models);
    for idx in 0..num_models {
        let tx = tx.clone();
        let api_key = api_key.to_string();
        let cfg = cfg.clone();
        let env = env.clone();
        let messages = messages.clone();
        handles.push(
            thread::Builder::new()
                .name(alloc::format!("ort-model-{idx}"))
                .spawn(move || {
                    let result = run_model_collect(api_key, cfg, env, messages, idx);
                    let _ = tx.send(result);
                })
                .map_err(|err| ort_err(ErrorKind::Other, err.to_string().into()))?,
        );
    }
    drop(tx);

    let mut first_error = None;
    for result in rx {
        match result {
            Ok(output) => {
                w.write_all(output.as_bytes())?;
                w.write_all(b"\n\n")?;
                w.flush()?;
            }
            Err(err) => {
                utils::print_string(c"active_prompt.next: ", &err.as_string());
                first_error.get_or_insert(err);
            }
        }
    }

    for handle in handles {
        if handle.join().is_err() && first_error.is_none() {
            first_error = Some(ort_error(ErrorKind::Other, "model thread panicked"));
        }
    }

    first_error.map_or(Ok(()), Err)
}

fn run_model_collect(
    api_key: String,
    cfg: Cfg,
    env: Env,
    messages: Vec<Message>,
    model_idx: usize,
) -> OrtResult<String> {
    let mut active_prompt = ActivePrompt::new(api_key, &cfg, messages, vec![], model_idx, &env)?;
    let mut output_writer = CollectedWriter::new();
    active_prompt.start()?;
    loop {
        match active_prompt.next()? {
            None => {
                output_writer.write(Response::Stats(active_prompt.stop()))?;
                output_writer.stop(true)?;
                return output_writer
                    .output
                    .take()
                    .ok_or_else(|| ort_error(ErrorKind::ResponseStreamError, "missing output"));
            }
            Some(events) => {
                for event in events {
                    output_writer.write(event)?;
                }
            }
        }
    }
}

pub trait PromptReader: ReadLine {}

pub struct ActivePrompt {
    api_key: String,
    cfg: Cfg,
    messages: Vec<Message>,
    tools: Vec<&'static Tool>,
    session_id: String,

    // When running multiple models, this thread should use this one
    model_idx: usize,

    reader: Option<Box<dyn PromptReader>>,

    stats: stats::Stats,
    tsc_calibration: Option<time::TscCalibration>,
    token_stream_start: Option<time::Ticks>,
    start: Option<time::Ticks>,
    num_tokens: usize,
    is_start: bool,
    is_first_reasoning: bool,
    is_first_content: bool,
    line_buf: String,

    pending_tool_calls: Vec<ToolCall>,
    logger: Option<Logger>,
}

impl ActivePrompt {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        api_key: String,
        cfg: &Cfg,
        messages: Vec<Message>,
        tools: Vec<&'static Tool>,
        model_idx: usize,
        env: &Env,
    ) -> OrtResult<Self> {
        let session_id = if model_idx == 0 {
            cfg.session_id.clone()
        } else {
            alloc::format!("{}-{model_idx}", cfg.session_id)
        };
        let model_id = cfg.models.get(model_idx).expect("Missing model name");
        let logger = if cfg.is_private {
            None
        } else {
            Some(Logger::new(env, &utils::slug(model_id.as_str()))?)
        };
        Ok(ActivePrompt {
            api_key,
            cfg: cfg.clone(),
            messages,
            tools,
            session_id,
            model_idx,
            reader: None,
            stats: Stats {
                // Default the model to the passed one, in case provider stats don't include it
                used_model: model_id.clone(),
                // Provider doesn't make sense for build.nvidia.com
                provider: "".to_string(),
                ..Default::default()
            },
            // TODO: Should we warn this CPU doesn't have TSC calibration, so no timing?
            //print_string(c"FATAL running tsc_calibration: ", &err.as_string());
            tsc_calibration: time::tsc_calibration().ok(),
            token_stream_start: None,
            start: None,
            num_tokens: 0,
            is_start: true,
            is_first_reasoning: true,
            is_first_content: true,
            line_buf: String::with_capacity(1024),
            pending_tool_calls: vec![],
            logger,
        })
    }

    /// Start the HTTP request
    pub fn start(&mut self) -> OrtResult<()> {
        let body = build_body(self.model_idx, &self.cfg, &self.messages, &self.tools)
            .context("build_body")?;
        if let Some(l) = self.logger.as_mut() {
            l.log(&body);
        }
        let (host, port, base_path) = http::split_url(&self.cfg.base_url);
        self.start = Some(time::Ticks::now());
        let addrs = if self.cfg.dns.is_empty() {
            let ips = resolver::resolve(host).context("resolver::resolve")?;
            ips.into_iter()
                .map(|ip| SocketAddr::new(ip, port))
                .collect()
        } else {
            self.cfg
                .dns
                .iter()
                .map(|a| {
                    let ip_addr = a.parse::<Ipv4Addr>().unwrap();
                    SocketAddr::new(IpAddr::V4(ip_addr), port)
                })
                .collect()
        };
        let mut buf_reader = http::chat_completions(
            &self.api_key,
            host,
            base_path,
            &self.session_id,
            addrs,
            &body,
        )
        .context("http::chat_completions")?;

        match http::skip_header(&mut buf_reader).context("http::skip_header")? {
            http::ResponseBody::Chunked => {
                // Transfer encoding chunked, this is what OpenRouter does.
                let chunk_reader = chunked::read::<_, MAX_CHUNK_SIZE>(buf_reader);
                self.reader = Some(Box::new(chunk_reader));
            }
            http::ResponseBody::ContentLength(len) => {
                // Content-Length with keep-alive. Stop at the body length.
                // Rare except for upstream errors which are non-streaming.
                let content_reader = ContentLengthReader::new(buf_reader, len);
                self.reader = Some(Box::new(OrtBufReader::new(content_reader)));
            }
            http::ResponseBody::UntilEof => {
                // OpenRouter does chunked. Only seen this on local dev server.
                self.reader = Some(Box::new(buf_reader));
            }
        }

        Ok(())
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> OrtResult<Option<Vec<Response>>> {
        let mut queue = vec![];

        loop {
            self.line_buf.clear();
            match self
                .reader
                .as_mut()
                .unwrap()
                .read_line(&mut self.line_buf)?
            {
                0 => {
                    // EOF
                    return Ok(None);
                }
                _ => {
                    // success
                }
            }
            let line = self.line_buf.trim();
            // utils::print_string(c"LEN: ", &crate::utils::num_to_string(line.len()));
            // utils::print_string(c"LINE: ", line);

            if self.is_start {
                // Very first message from server, usually
                // : OPENROUTER PROCESSING
                queue.push(Response::Start);
                self.is_start = false;
                return Ok(Some(queue));
            }

            // SSE heartbeats and blank lines
            if line.is_empty() || line.starts_with(':') {
                continue;
            }
            // Skip HTTP headers
            let Some(data) = line.strip_prefix("data: ") else {
                continue;
            };
            if data == "[DONE]" {
                return Ok(None);
            }

            // Log now that it's interesting
            if let Some(l) = self.logger.as_mut() {
                l.log(data);
            }

            // Each data: line is a JSON chunk in OpenAI streaming format
            match ChatCompletionsResponse::from_json(data) {
                Ok(mut v) => {
                    // Handle last message which contains the "usage" key
                    // Do this before getting choices because it's empty on last message.
                    if let Some(usage) = v.usage {
                        self.stats.cost_in_cents = Some(usage.cost as f64 * 100.0); // convert to cents
                        self.stats.web_search_requests = usage.web_search_requests;
                        if let Some(provider) = v.provider {
                            self.stats.provider = provider;
                        }
                        if let Some(model) = v.model {
                            self.stats.used_model = model;
                        }
                    }

                    // Standard OpenAI stream delta shape
                    let Some(choice) = v.choices.pop() else {
                        continue;
                    };

                    let has_reasoning = choice
                        .delta
                        .reasoning
                        .as_ref()
                        .map(|x| !x.is_empty())
                        .unwrap_or(false);
                    let content = choice.delta.text();
                    let has_content = content.map(|x| !x.is_empty()).unwrap_or(false);
                    let has_tool_calls = !choice.delta.tool_calls.is_empty();
                    let is_finished = choice.finish_reason.is_some();

                    if !(has_reasoning || has_content || has_tool_calls || is_finished) {
                        continue;
                    }

                    // Record time to first token
                    if self.stats.time_to_first_token.is_none() {
                        let first_token = time::Ticks::now();
                        self.stats.time_to_first_token = self
                            .tsc_calibration
                            .map(|tc| time::elapsed_duration(self.start.unwrap(), first_token, tc));
                        self.token_stream_start = Some(time::Ticks::now());
                    }

                    // Handle tool calls
                    if has_tool_calls {
                        // TODO: Think about ownership, reduce copying
                        for tool_call in &choice.delta.tool_calls {
                            match self.pending_tool_calls.get_mut(tool_call.index as usize) {
                                Some(pending) => {
                                    pending.update_from(tool_call);
                                }
                                None => {
                                    self.pending_tool_calls.push(tool_call.clone());
                                }
                            }
                        }
                    }

                    // Handle reasoning content
                    if let Some(reasoning_content) = choice.delta.reasoning.as_ref()
                        && !reasoning_content.is_empty()
                    {
                        self.num_tokens += 1;
                        if self.is_first_reasoning {
                            if reasoning_content.trim().is_empty() {
                                // Don't allow starting with carriage return or blank space, that messes up the display
                                continue;
                            }
                            queue.push(Response::Think(ThinkEvent::Start));
                            self.is_first_reasoning = false;
                        }
                        let r_event =
                            Response::Think(ThinkEvent::Content(reasoning_content.to_string()));
                        queue.push(r_event);
                    }

                    // Handle regular content
                    if let Some(content) = content
                        && !content.is_empty()
                    {
                        self.num_tokens += 1;
                        if self.is_first_content && content.trim().is_empty() {
                            // Don't allow starting with carriage return or blank space, that messes up the display
                            if queue.is_empty() {
                                continue;
                            } else {
                                return Ok(Some(queue));
                            }
                        }
                        // If we signaled the open (!is_first_reasoning)
                        // and we haven't signaled the close yet (is_first_reasoning),
                        // signal the close.
                        if !self.is_first_reasoning && self.is_first_content {
                            queue.push(Response::Think(ThinkEvent::Stop));
                            self.is_first_content = false;
                        }
                        let r_event = Response::Content(content.to_string());
                        queue.push(r_event);
                    }

                    if choice.is_tool_call_finish() {
                        let event =
                            Response::ToolCalls(core::mem::take(&mut self.pending_tool_calls));
                        queue.push(event);
                    }
                }
                Err(err) => {
                    utils::print_string(c"Malformed: ", &err);
                }
            }

            if queue.is_empty() && !self.pending_tool_calls.is_empty() {
                // Tool calls are sometimes spread over several messages
                continue;
            }

            return Ok(Some(queue));
        }
    }

    pub fn stop(&mut self) -> Stats {
        if let Some(tc) = self.tsc_calibration {
            let now = time::Ticks::now();
            if let Some(start) = self.start.take() {
                self.stats.elapsed_time = time::elapsed_duration(start, now, tc);
            }
            if let Some(token_stream_start) = self.token_stream_start {
                let stream_elapsed_time = time::elapsed_duration(token_stream_start, now, tc);
                self.stats.inter_token_latency_ms =
                    stream_elapsed_time.as_millis() / max(self.num_tokens, 1) as u128;
            }
        };
        self.stats.clone()
    }

    /*
    fn has_pending_data(&self) -> bool {
        self.reader
            .as_ref()
            .map(|reader| reader.has_pending_data())
            .unwrap_or(false)
    }
    */
}
