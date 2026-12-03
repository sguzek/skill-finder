//! Direct, noninteractive batch embedding adapters.
use super::{Embedder, EmbeddingConfig, checked_vector, protocol};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) struct CliEmbedder {
    config: EmbeddingConfig,
    data: PathBuf,
    dimension: Option<usize>,
}

impl CliEmbedder {
    pub(super) fn new(root: &Path, config: &EmbeddingConfig) -> Result<Self, String> {
        Self::new_at(&root.join(".index/data"), config)
    }

    pub(super) fn new_at(data: &Path, config: &EmbeddingConfig) -> Result<Self, String> {
        let program = config
            .options
            .cli_program
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(failure)?;
        let extension = Path::new(program)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if ["bat", "cmd"]
            .iter()
            .any(|value| extension.eq_ignore_ascii_case(value))
        {
            return Err("The CLI adapter must be a native executable. Run a script through its interpreter using cli_program and literal cli_args.".into());
        }
        Ok(Self {
            config: config.clone(),
            data: data.to_path_buf(),
            dimension: config.options.dimensions,
        })
    }

    fn run(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        fs::create_dir_all(&self.data).map_err(|_| failure())?;
        let mut input = tempfile::NamedTempFile::new_in(&self.data).map_err(|_| failure())?;
        let mut output = tempfile::NamedTempFile::new_in(&self.data).map_err(|_| failure())?;
        serde_json::to_writer(input.as_file_mut(), &self.payload(texts)).map_err(|_| failure())?;
        input.flush().map_err(|_| failure())?;
        let mut child = self.spawn_adapter(&input, &output)?;
        let timeout = Duration::from_secs(self.config.options.cli_timeout_seconds);
        wait_for_exit(&mut child, timeout)?;
        let bytes = read_bounded_output(&mut output)?;
        let response: Value = serde_json::from_slice(&bytes).map_err(|_| failure())?;
        protocol::ordered_vectors(&response, texts.len())
    }

    /// Starts the adapter with the prepared input on stdin and the response file as stdout.
    fn spawn_adapter(
        &self,
        input: &tempfile::NamedTempFile,
        output: &tempfile::NamedTempFile,
    ) -> Result<Child, String> {
        let mut command = Command::new(
            self.config
                .options
                .cli_program
                .as_deref()
                .ok_or_else(failure)?,
        );
        command
            .args(&self.config.options.cli_args)
            .stdin(Stdio::from(input.reopen().map_err(|_| failure())?))
            .stdout(Stdio::from(output.reopen().map_err(|_| failure())?))
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command.spawn().map_err(|_| failure())
    }

    fn payload(&self, texts: &[String]) -> Value {
        let mut body = json!({"model":self.config.model,"input":texts,"input_type":"document","parameters":self.config.options.document_parameters});
        if let Some(dimensions) = self.config.options.dimensions {
            body["dimensions"] = json!(dimensions);
        }
        if let Some(name) = &self.config.api_key_env {
            body["credential_env"] = json!(name);
        }
        body
    }
}

impl Embedder for CliEmbedder {
    fn embed(&mut self, text: &str) -> Result<Vec<f32>, String> {
        self.embed_batch(&[text.to_owned()])
            .pop()
            .ok_or_else(failure)?
    }

    fn embed_batch(&mut self, texts: &[String]) -> Vec<Result<Vec<f32>, String>> {
        if texts.is_empty() {
            return Vec::new();
        }
        match self.run(texts) {
            Ok(vectors) => vectors
                .into_iter()
                .map(|vector| checked_vector(vector, &mut self.dimension, "CLI"))
                .collect(),
            Err(error) => texts.iter().map(|_| Err(error.clone())).collect(),
        }
    }
}

/// Waits for the adapter to exit within `timeout`; a failed exit, a timeout, or a failed wait is an error.
fn wait_for_exit(child: &mut Child, timeout: Duration) -> Result<(), String> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return exit_result(status.success()),
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(10)),
            _ => return Err(stop_child(child)),
        }
    }
}

/// Maps the adapter's exit status to the batch result.
fn exit_result(success: bool) -> Result<(), String> {
    if success { Ok(()) } else { Err(failure()) }
}

/// Kills and reaps an adapter that must not keep running, and returns the adapter failure text.
fn stop_child(child: &mut Child) -> String {
    let _ = child.kill();
    let _ = child.wait();
    failure()
}

/// Reads the adapter's response file, refusing any response over 64 MiB.
fn read_bounded_output(output: &mut tempfile::NamedTempFile) -> Result<Vec<u8>, String> {
    // Bound response parsing memory independently of adapter verbosity.
    let mut bytes = Vec::new();
    output
        .as_file_mut()
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| failure())?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(failure());
    }
    Ok(bytes)
}

fn failure() -> String {
    "The batch CLI embedding adapter failed, timed out, or returned an invalid response. Check cli_program, cli_args, credentials, and the adapter protocol; adapter output is withheld.".into()
}
