use anyhow::{Result, anyhow, bail};
use clanman_protocol::{ChatInput, ChatInputChoice, ChatInputResponse, SessionStatus};
use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::state::DaemonState;

#[derive(Default)]
pub struct InputTracker {
    pending: Mutex<HashMap<Uuid, VecDeque<PendingInput>>>,
    terminal_answers: tokio::sync::Mutex<HashMap<Uuid, Uuid>>,
}

struct PendingInput {
    status: SessionStatus,
    input: ChatInput,
    reply: oneshot::Sender<String>,
}

impl InputTracker {
    pub fn status(&self, session: Uuid) -> Option<SessionStatus> {
        self.pending
            .lock()
            .unwrap()
            .get(&session)?
            .front()
            .map(|p| p.status.clone())
    }

    pub fn request(
        &self,
        session: Uuid,
        reason: &str,
        snippet: String,
        choices: Vec<ChatInputChoice>,
        accepts_text: bool,
        secret: bool,
    ) -> (Uuid, oneshot::Receiver<String>) {
        let input = ChatInput {
            id: Uuid::new_v4(),
            choices,
            accepts_text,
            secret,
        };
        let status = SessionStatus::NeedsAttention {
            reason: reason.into(),
            prompt_snippet: snippet,
            response_format: None,
            input: Some(input.clone()),
        };
        let (reply, receive) = oneshot::channel();
        let id = input.id;
        self.pending
            .lock()
            .unwrap()
            .entry(session)
            .or_default()
            .push_back(PendingInput {
                status,
                input,
                reply,
            });
        (id, receive)
    }

    pub async fn ask(
        &self,
        session: Uuid,
        title: &str,
        prompt: String,
        choices: Vec<ChatInputChoice>,
        accepts_text: bool,
        secret: bool,
    ) -> Result<String> {
        let (id, reply) = self.request(session, title, prompt, choices, accepts_text, secret);
        let _pending = PendingQuestion {
            tracker: self,
            session,
            id,
        };
        Ok(reply.await?)
    }

    pub fn remove(&self, session: Uuid, input: Uuid) {
        let mut pending = self.pending.lock().unwrap();
        if let Some(queue) = pending.get_mut(&session) {
            queue.retain(|item| item.input.id != input);
            if queue.is_empty() {
                pending.remove(&session);
            }
        }
    }

    pub fn clear(&self, session: Uuid) {
        self.pending.lock().unwrap().remove(&session);
    }

    pub async fn clear_session(&self, session: Uuid) {
        self.clear(session);
        self.terminal_answers.lock().await.remove(&session);
    }

    fn answer(&self, session: Uuid, req: &ChatInputResponse) -> Result<bool> {
        let mut pending = self.pending.lock().unwrap();
        let Some(queue) = pending.get_mut(&session) else {
            return Ok(false);
        };
        let item = queue
            .front()
            .ok_or_else(|| anyhow!("The prompt has closed"))?;
        validate(&item.input, req)?;
        let item = queue.pop_front().unwrap();
        if queue.is_empty() {
            pending.remove(&session);
        }
        item.reply
            .send(req.answer.clone())
            .map_err(|_| anyhow!("The prompt has closed"))?;
        Ok(true)
    }

    pub async fn terminal_status(&self, session: Uuid, pane: &str) -> Option<SessionStatus> {
        let mut answers = self.terminal_answers.lock().await;
        let seen = answers.get(&session).copied();
        let prompt = terminal_input(pane);
        if seen.is_some() && seen == prompt.as_ref().map(|prompt| prompt.input.id) {
            return None;
        }
        answers.remove(&session);
        prompt.map(|prompt| prompt.status)
    }
}

struct PendingQuestion<'a> {
    tracker: &'a InputTracker,
    session: Uuid,
    id: Uuid,
}

impl Drop for PendingQuestion<'_> {
    fn drop(&mut self) {
        self.tracker.remove(self.session, self.id);
    }
}

pub async fn respond(st: &DaemonState, session_id: Uuid, req: ChatInputResponse) -> Result<()> {
    let session = st
        .store
        .get_session(session_id)?
        .ok_or_else(|| anyhow!("Session not found"))?;
    if st.chat.input.answer(session_id, &req)? {
        return Ok(());
    }
    if st.chat.is_working(session_id) || !st.tmux.pane_alive(&session.tmux_session).await {
        bail!("The prompt has closed");
    }
    let mut answers = st.chat.input.terminal_answers.lock().await;
    let pane = st.tmux.capture_pane(&session.tmux_session, 0).await?;
    let prompt = terminal_input(&pane).ok_or_else(|| anyhow!("The prompt has closed"))?;
    validate(&prompt.input, &req)?;
    if answers.get(&session_id) == Some(&req.input_id) {
        bail!("This prompt already has a response");
    }
    if prompt.input.accepts_text || prompt.yes_no {
        st.tmux
            .send_keys(&session.tmux_session, &req.answer, true)
            .await?;
    } else if req.answer == "submit" {
        st.tmux
            .send_named_keys(&session.tmux_session, &["Enter"])
            .await?;
    } else if let Some(selected) = prompt.selected {
        let index = prompt
            .input
            .choices
            .iter()
            .position(|choice| choice.id == req.answer)
            .ok_or_else(|| anyhow!("Invalid choice"))?;
        let key = if index < selected { "Up" } else { "Down" };
        let mut keys = vec![key; index.abs_diff(selected)];
        keys.push(if prompt.multiselect { "Space" } else { "Enter" });
        st.tmux
            .send_named_keys(&session.tmux_session, &keys)
            .await?;
    } else {
        let answer = if req.answer == "continue" {
            ""
        } else {
            &req.answer
        };
        st.tmux
            .send_keys(&session.tmux_session, answer, true)
            .await?;
    }
    answers.insert(session_id, req.input_id);
    Ok(())
}

fn validate(input: &ChatInput, req: &ChatInputResponse) -> Result<()> {
    if input.id != req.input_id {
        bail!("This prompt has changed. Check the latest prompt in chat.");
    }
    if input.choices.iter().any(|choice| choice.id == req.answer)
        || (input.accepts_text
            && !req.answer.trim().is_empty()
            && !req.answer.chars().any(char::is_control))
    {
        return Ok(());
    }
    bail!("Choose an offered option or enter a valid reply")
}

pub struct TerminalInput {
    pub status: SessionStatus,
    input: ChatInput,
    selected: Option<usize>,
    yes_no: bool,
    multiselect: bool,
}

fn menu_row(line: &str) -> Option<(&str, &str, bool)> {
    let selected = line.starts_with(['❯', '›', '>', '➤', '▸']);
    let line = line
        .trim_start_matches(['❯', '›', '>', '➤', '▸'])
        .trim_start();
    let (number, label) = line.split_once(['.', ')', ':'])?;
    let label = label.trim();
    (number.len() <= 2 && number.parse::<u8>().is_ok() && !label.is_empty())
        .then_some((number, label, selected))
}

pub(crate) fn is_menu_row(line: &str) -> bool {
    menu_row(line).is_some()
}

struct UnnumberedMenu {
    rows: Vec<(String, String, bool)>,
    snippet: String,
}

fn unnumbered_cursor_menu(pane: &str) -> Option<UnnumberedMenu> {
    // Split the tail of the pane into paragraphs (contiguous non-empty lines).
    let mut paragraphs: Vec<Vec<String>> = Vec::new();
    let mut current = Vec::new();
    for raw in pane.lines() {
        let cleaned = raw
            .trim_matches(|c: char| c.is_whitespace() || "│┃║╭╮╰╯─═".contains(c))
            .to_owned();
        if cleaned.is_empty() {
            if !current.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
        } else {
            current.push(cleaned);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }
    let start_para = paragraphs.len().saturating_sub(8);
    for idx in (start_para..paragraphs.len()).rev() {
        let block = &paragraphs[idx];
        if block.len() < 2 || block.len() > 10 {
            continue;
        }
        let cursor_indices: Vec<usize> = block
            .iter()
            .enumerate()
            .filter_map(|(i, line)| {
                let mut chars = line.chars();
                let first = chars.next()?;
                let rest = chars.as_str();
                (matches!(first, '❯' | '›' | '>' | '➤' | '▸')
                    && rest.starts_with(char::is_whitespace)
                    && !rest.trim().is_empty())
                .then_some(i)
            })
            .collect();
        if cursor_indices.len() != 1 {
            continue;
        }
        let rows: Vec<(String, String, bool)> = block
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let selected = i == cursor_indices[0];
                let label = if selected {
                    line.trim_start_matches(['❯', '›', '>', '➤', '▸'])
                        .trim()
                        .to_owned()
                } else {
                    line.trim().to_owned()
                };
                ((i + 1).to_string(), label, selected)
            })
            .collect();
        let snippet_start = idx.saturating_sub(3);
        let snippet = paragraphs[snippet_start..=idx]
            .iter()
            .flat_map(|p| p.iter().cloned())
            .collect::<Vec<_>>()
            .join("\n");
        return Some(UnnumberedMenu { rows, snippet });
    }
    None
}

pub fn terminal_input(pane: &str) -> Option<TerminalInput> {
    let lines: Vec<_> = pane
        .lines()
        .map(|line| line.trim_matches(|c: char| c.is_whitespace() || "│┃║╭╮╰╯─═".contains(c)))
        .filter(|line| !line.is_empty())
        .collect();
    let recent = &lines[lines.len().saturating_sub(14)..];
    let lower = recent.join("\n").to_ascii_lowercase();
    let rows: Vec<_> = recent
        .iter()
        .enumerate()
        .filter_map(|(i, line)| menu_row(line).map(|row| (i, row)))
        .collect();
    let has_cursor = rows.iter().any(|(_, (_, _, selected))| *selected);
    let menu_instructions = lower.contains("select an option")
        || lower.contains("enter to select")
        || lower.contains("enter to confirm")
        || lower.contains("enter confirm")
        || lower.contains("↑/↓ navigate")
        || lower.contains("arrow keys")
        || lower.contains("choose an option");
    let last = recent.last()?.to_ascii_lowercase();
    let idle_composer = last == ">"
        || last == "❯"
        || last == "›"
        || last.starts_with("> ")
        || last.starts_with("❯ ")
        || last.starts_with("› ");
    let choice = |id: &str, label: &str| ChatInputChoice {
        id: id.into(),
        label: label.into(),
    };
    let mut selected = None;
    let mut accepts_text = false;
    let mut yes_no = false;
    let mut multiselect = false;
    let mut choices;
    let snippet;
    let reason;
    if rows.len() >= 2
        && (has_cursor || menu_instructions)
        && rows.windows(2).all(|pair| pair[0].0 + 1 == pair[1].0)
    {
        selected = rows.iter().position(|(_, (_, _, active))| *active);
        if selected.is_none()
            && (lower.contains("arrow keys")
                || lower.contains("enter to select")
                || lower.contains("enter to confirm")
                || lower.contains("↑/↓ navigate"))
        {
            selected = Some(0);
        }
        multiselect = selected.is_some()
            && (lower.contains("space to select") || lower.contains("space to toggle"));
        choices = rows
            .iter()
            .map(|(_, (id, label, _))| {
                if multiselect {
                    choice(id, &format!("Toggle {label}"))
                } else {
                    choice(id, label)
                }
            })
            .collect::<Vec<_>>();
        if multiselect {
            choices.push(choice("submit", "Submit selection"));
        }
        snippet = recent[rows[0].0.saturating_sub(5)..].join("\n");
        reason = "Choose an option";
    } else if menu_instructions
        && !crate::chat_runner::tui_input_ready(pane)
        && let Some(UnnumberedMenu {
            rows: menu_rows,
            snippet: menu_snippet,
        }) = unnumbered_cursor_menu(pane)
    {
        selected = menu_rows.iter().position(|(_, _, active)| *active);
        multiselect = selected.is_some()
            && (lower.contains("space to select") || lower.contains("space to toggle"));
        choices = menu_rows
            .iter()
            .map(|(id, label, _)| {
                if multiselect {
                    choice(id, &format!("Toggle {label}"))
                } else {
                    choice(id, label)
                }
            })
            .collect();
        if multiselect {
            choices.push(choice("submit", "Submit selection"));
        }
        snippet = menu_snippet;
        reason = "Choose an option";
    } else if !idle_composer
        && ["[y/n]", "(y/n)", "[yes/no]", "(yes/no)"]
            .iter()
            .any(|marker| last.contains(marker))
    {
        let long = last.contains("yes/no");
        choices = vec![
            choice(if long { "yes" } else { "y" }, "Yes"),
            choice(if long { "no" } else { "n" }, "No"),
        ];
        yes_no = !long;
        snippet = recent.join("\n");
        reason = "Waiting for confirmation";
    } else if last.contains("press enter to continue")
        || last.contains("press return to continue")
        || last.contains("press enter to close")
    {
        choices = vec![choice("continue", "Continue")];
        snippet = recent.join("\n");
        reason = "Waiting to continue";
    } else if !idle_composer
        && (last.contains("waiting for input")
            || last.starts_with("enter your ")
            || last.starts_with("please enter ")
            || last.starts_with("type your "))
    {
        choices = Vec::new();
        accepts_text = true;
        snippet = recent.join("\n");
        reason = "Waiting for a reply";
    } else {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    snippet.hash(&mut hasher);
    let input = ChatInput {
        id: Uuid::from_u128(hasher.finish() as u128),
        choices,
        accepts_text,
        secret: accepts_text && (last.contains("password") || last.contains("passphrase")),
    };
    let status = SessionStatus::NeedsAttention {
        reason: reason.into(),
        prompt_snippet: snippet,
        response_format: yes_no.then_some(clanman_protocol::ApprovalFormat::YesNo),
        input: Some(input.clone()),
    };
    Some(TerminalInput {
        status,
        input,
        selected,
        yes_no,
        multiselect,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_menus_keep_harness_choices_and_selection() {
        let pane = "Do you trust the files in this folder?\n\n ❯ 1. Yes, I trust this folder\n   2. No, exit\n\n Enter to confirm\n";
        let prompt = terminal_input(pane).unwrap();
        assert_eq!(prompt.selected, Some(0));
        assert_eq!(prompt.input.choices[1].label, "No, exit");
        assert!(terminal_input("1. First point\n2. Second point\n❯\n").is_none());
    }

    #[test]
    fn detects_agy_unnumbered_trust_dialog_without_false_positive_on_idle_composer() {
        let trust = concat!(
            "Do you trust the contents of this project?\n\n",
            "Antigravity CLI requires permission to read, edit, and execute files here.\n\n",
            "> Yes, I trust this folder\n",
            "  No, exit\n\n",
            "  ↑/↓ Navigate · enter Confirm\n",
            "                                              auto · Gemini 4 Neon · high\n",
        );
        let prompt = terminal_input(trust).unwrap();
        assert_eq!(prompt.selected, Some(0));
        assert_eq!(prompt.input.choices.len(), 2);
        assert_eq!(prompt.input.choices[0].label, "Yes, I trust this folder");
        assert_eq!(prompt.input.choices[1].label, "No, exit");

        let idle_agy = concat!(
            "────────────────────────────────────────\n",
            "> Auto mode: edits & safe commands auto-approved (shift+tab to cycle)\n",
            "────────────────────────────────────────\n",
            "? for shortcuts                         auto · Gemini 4 Neon · high\n",
        );
        assert!(terminal_input(idle_agy).is_none());

        let idle_codex = concat!(
            "────────────────────────────────────────\n",
            "› Ask Codex to do anything\n",
            "────────────────────────────────────────\n",
            "  GPT-6.2-Sol low · /tmp/demo\n",
        );
        assert!(terminal_input(idle_codex).is_none());
    }

    #[test]
    fn terminal_replies_match_the_requested_format() {
        for (pane, choice) in [
            ("Enable this setting? [y/N]", "n"),
            ("Confirm [yes/no]", "no"),
            ("Press Enter to continue", "continue"),
        ] {
            let prompt = terminal_input(pane).unwrap();
            assert!(
                prompt
                    .input
                    .choices
                    .iter()
                    .any(|option| option.id == choice)
            );
        }
        assert!(
            terminal_input("Please enter your name:")
                .unwrap()
                .input
                .accepts_text
        );
    }

    #[tokio::test]
    async fn answers_are_bound_to_the_current_prompt_and_consumed_once() {
        let tracker = InputTracker::default();
        let session = Uuid::new_v4();
        let choices = vec![ChatInputChoice {
            id: "allow_once".into(),
            label: "Allow once".into(),
        }];
        let (first, first_reply) = tracker.request(
            session,
            "Permission",
            "Tool A".into(),
            choices.clone(),
            false,
            false,
        );
        let (second, second_reply) = tracker.request(
            session,
            "Permission",
            "Tool B".into(),
            choices,
            false,
            false,
        );
        let response = |input_id, answer: &str| ChatInputResponse {
            input_id,
            answer: answer.into(),
        };
        assert!(
            tracker
                .answer(session, &response(second, "allow_once"))
                .is_err()
        );
        assert!(
            tracker
                .answer(session, &response(first, "invalid"))
                .is_err()
        );
        assert!(
            tracker
                .answer(session, &response(first, "allow_once"))
                .unwrap()
        );
        assert_eq!(first_reply.await.unwrap(), "allow_once");
        assert!(
            tracker
                .answer(session, &response(first, "allow_once"))
                .is_err()
        );
        assert!(
            tracker
                .answer(session, &response(second, "allow_once"))
                .unwrap()
        );
        assert_eq!(second_reply.await.unwrap(), "allow_once");
        assert!(tracker.status(session).is_none());
    }
}
