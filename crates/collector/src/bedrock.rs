//! One question to a model on Bedrock.

use std::time::Duration;

use aws_sdk_bedrockruntime::Client;
use aws_sdk_bedrockruntime::config::Builder;
use aws_sdk_bedrockruntime::config::timeout::TimeoutConfig;
use aws_sdk_bedrockruntime::error::{BuildError, DisplayErrorContext};
use aws_sdk_bedrockruntime::types::{
    ContentBlock, ConversationRole, InferenceConfiguration, Message, SystemContentBlock,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AskError {
    #[error("the model did not answer: {0}")]
    Call(String),
    #[error("the request could not be built: {0}")]
    Request(#[from] BuildError),
}

pub struct Question {
    pub system: &'static str,
    pub prompt: String,
    pub max_tokens: i32,
    pub temperature: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub input_tokens: Option<i32>,
    pub output_tokens: Option<i32>,
}

pub struct Model {
    client: Client,
    pub id: String,
}

impl Model {
    /// The timeout is for the answer with its retries.
    pub fn new(config: &aws_config::SdkConfig, id: String, timeout: Duration) -> Self {
        let timeout = TimeoutConfig::builder().operation_timeout(timeout).build();
        let config = Builder::from(config).timeout_config(timeout).build();
        Self {
            client: Client::from_conf(config),
            id,
        }
    }

    pub async fn ask(&self, question: Question) -> Result<Answer, AskError> {
        let message = Message::builder()
            .role(ConversationRole::User)
            .content(ContentBlock::Text(question.prompt))
            .build()?;
        let limits = InferenceConfiguration::builder()
            .max_tokens(question.max_tokens)
            .temperature(question.temperature)
            .build();
        let answer = self
            .client
            .converse()
            .model_id(&self.id)
            .system(SystemContentBlock::Text(question.system.to_owned()))
            .messages(message)
            .inference_config(limits)
            .send()
            .await
            .map_err(|error| AskError::Call(DisplayErrorContext(&error).to_string()))?;
        let text = answer
            .output()
            .and_then(|output| output.as_message().ok())
            .and_then(|message| message.content().first())
            .and_then(|content| content.as_text().ok())
            .cloned()
            .unwrap_or_default();
        let usage = answer.usage();
        Ok(Answer {
            text,
            input_tokens: usage.map(|usage| usage.input_tokens()),
            output_tokens: usage.map(|usage| usage.output_tokens()),
        })
    }
}

/// The model wraps its JSON in a Markdown fence even when told not to.
pub fn without_fence(answer: &str) -> &str {
    let answer = answer.trim();
    let opened = answer
        .strip_prefix("```")
        .and_then(|rest| rest.split_once('\n'));
    let Some((_, inside)) = opened else {
        return answer;
    };
    inside
        .rsplit_once("```")
        .map_or(inside, |(inside, _)| inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fence_is_taken_off_even_if_it_is_not_closed() {
        for answer in [
            "{}",
            "```json\n{}\n```",
            "```\n{}",
            " ```json\n{}\n```\nDone.",
        ] {
            assert_eq!(without_fence(answer).trim(), "{}", "{answer}");
        }
    }
}
