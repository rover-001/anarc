use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum AgentRequest {
    See {
        tab_id: Option<String>,
        scope: Option<String>,
        #[serde(default)]
        max_name_len: Option<usize>,
    },
    Read {
        tab_id: Option<String>,
        target: Option<String>,
        mode: Option<String>,
        max: Option<usize>,
    },
    Find {
        tab_id: Option<String>,
        query: String,
    },
    Tabs,
    Doctor,
    Do {
        tab_id: Option<String>,
        ops: String,
        #[serde(default)]
        delay_ms: Option<u64>,
    },
    Scroll {
        tab_id: Option<String>,
        #[serde(default)]
        direction: Option<String>,
        #[serde(default)]
        amount: Option<String>,
        #[serde(default)]
        target: Option<String>,
    },
    Shot {
        tab_id: Option<String>,
        target: Option<String>,
        scale: Option<f32>,
    },
    Eval {
        tab_id: Option<String>,
        script: String,
    },
    SetValue {
        tab_id: Option<String>,
        target: Option<String>,
        value: String,
        mode: Option<String>,
        #[serde(default)]
        no_wait: Option<bool>,
        #[serde(default)]
        wait_ms: Option<u64>,
    },
    WaitFor {
        tab_id: Option<String>,
        condition: String,
        target: Option<String>,
        timeout_ms: Option<u64>,
    },
    Downloads {
        #[serde(default)]
        limit: Option<usize>,
        #[serde(default)]
        wait_ms: Option<u64>,
        #[serde(default)]
        query: Option<String>,
    },
    Attach {
        space_id: Option<String>,
    },
    Cleanup {
        #[serde(default)]
        task_id: Option<String>,
        #[serde(default)]
        keep_failed: Option<bool>,
    },
    MarkFailed {
        tab_id: String,
        #[serde(default)]
        failed: Option<bool>,
    },
    Pause,
    Resume,
    Status,
}

impl AgentRequest {
    pub fn op(&self) -> &'static str {
        match self {
            Self::See { .. } => "see",
            Self::Read { .. } => "read",
            Self::Find { .. } => "find",
            Self::Do { .. } => "do",
            Self::Scroll { .. } => "scroll",
            Self::Shot { .. } => "shot",
            Self::Eval { .. } => "eval",
            Self::SetValue { .. } => "set_value",
            Self::WaitFor { .. } => "wait_for",
            Self::Downloads { .. } => "downloads",
            Self::Tabs => "tabs",
            Self::Doctor => "doctor",
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Status => "status",
            Self::Attach { .. } => "attach",
            Self::Cleanup { .. } => "cleanup",
            Self::MarkFailed { .. } => "mark_failed",
        }
    }

    pub fn target_tab(&self) -> Option<&str> {
        match self {
            Self::See { tab_id, .. }
            | Self::Read { tab_id, .. }
            | Self::Find { tab_id, .. }
            | Self::Do { tab_id, .. }
            | Self::Scroll { tab_id, .. }
            | Self::Shot { tab_id, .. }
            | Self::Eval { tab_id, .. }
            | Self::SetValue { tab_id, .. }
            | Self::WaitFor { tab_id, .. } => tab_id.as_deref(),
            _ => None,
        }
    }

    pub fn target_tab_mut(&mut self) -> Option<&mut Option<String>> {
        match self {
            Self::See { tab_id, .. }
            | Self::Read { tab_id, .. }
            | Self::Find { tab_id, .. }
            | Self::Do { tab_id, .. }
            | Self::Scroll { tab_id, .. }
            | Self::Shot { tab_id, .. }
            | Self::Eval { tab_id, .. }
            | Self::SetValue { tab_id, .. }
            | Self::WaitFor { tab_id, .. } => Some(tab_id),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentResponse {
    pub ok: bool,
    #[serde(skip)]
    pub pending_tab: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl AgentResponse {
    pub fn success(msg: impl Into<String>) -> Self {
        Self {
            ok: true,
            pending_tab: None,
            result: Some(msg.into()),
            error: None,
        }
    }

    pub fn err(err: impl Into<String>) -> Self {
        Self {
            ok: false,
            pending_tab: None,
            result: None,
            error: Some(err.into()),
        }
    }
}
