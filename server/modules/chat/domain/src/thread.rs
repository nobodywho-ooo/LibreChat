use std::collections::HashMap;

use crate::{Message, MessageId};

#[derive(Debug, Clone, Default)]
pub struct Thread {
    messages: HashMap<MessageId, Message>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("the parent message is not in this conversation")]
pub struct UnknownParent;

impl Thread {
    pub fn restore(messages: Vec<Message>) -> Self {
        Self {
            messages: messages.into_iter().map(|m| (m.id(), m)).collect(),
        }
    }

    pub fn append(&mut self, message: Message) -> Result<(), UnknownParent> {
        if let Some(parent) = message.parent_id()
            && !self.messages.contains_key(&parent)
        {
            return Err(UnknownParent);
        }
        self.messages.insert(message.id(), message);
        Ok(())
    }

    pub fn collect_branch_to(&self, leaf: MessageId) -> Vec<&Message> {
        let mut branch = Vec::new();
        let mut next = Some(leaf);
        while let Some(message) = next.and_then(|id| self.messages.get(&id)) {
            if branch.len() == self.messages.len() {
                break;
            }
            branch.push(message);
            next = message.parent_id();
        }
        branch.reverse();
        branch
    }
}

#[cfg(test)]
mod tests {
    use shared_domain::UserId;

    use super::*;
    use crate::{ConversationId, MessageText};

    fn build_message(conversation: ConversationId, parent: Option<MessageId>, text: &str) -> Message {
        Message::from_user(
            MessageId::new(),
            conversation,
            parent,
            UserId::new(),
            MessageText::parse(text).unwrap_or_else(|_| unreachable!()),
        )
    }

    #[test]
    fn a_branch_follows_parents_and_skips_sibling_branches() {
        let conversation = ConversationId::new();
        let root = build_message(conversation, None, "root");
        let first = build_message(conversation, Some(root.id()), "first branch");
        let second = build_message(conversation, Some(root.id()), "second branch");
        let leaf = build_message(conversation, Some(second.id()), "leaf");
        let thread = Thread::restore(vec![root.clone(), first, second.clone(), leaf.clone()]);

        let branch: Vec<_> = thread
            .collect_branch_to(leaf.id())
            .iter()
            .map(|m| m.id())
            .collect();

        assert_eq!(branch, [root.id(), second.id(), leaf.id()]);
    }

    #[test]
    fn appending_needs_the_parent_in_the_thread() {
        let conversation = ConversationId::new();
        let mut thread = Thread::default();
        let root = build_message(conversation, None, "root");
        thread.append(root.clone()).unwrap_or_else(|_| unreachable!());

        let orphan = build_message(conversation, Some(MessageId::new()), "orphan");
        assert_eq!(thread.append(orphan.clone()), Err(UnknownParent));
        assert!(thread.collect_branch_to(orphan.id()).is_empty());

        let reply = build_message(conversation, Some(root.id()), "reply");
        assert_eq!(thread.append(reply.clone()), Ok(()));
        assert_eq!(thread.collect_branch_to(reply.id()).len(), 2);
    }
}
