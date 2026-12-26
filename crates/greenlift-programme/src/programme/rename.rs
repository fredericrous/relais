//! The text edits of `greenlift programme rename-ticket`: pure functions from a
//! file's text to its new text, so the verb's shell only reads and writes.

/// Whether `ch` can continue a ticket stem.
fn continues_stem(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'
}

/// `text` with each whole-word mention of the stem `old` named `new`. A
/// mention that continues into a longer stem (`old-more`) is left alone.
pub fn replace_stem(text: &str, old: &str, new: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(old) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + old.len()..].chars().next();
        let whole = !before.is_some_and(continues_stem) && !after.is_some_and(continues_stem);
        out.push_str(&rest[..at]);
        out.push_str(if whole { new } else { old });
        rest = &rest[at + old.len()..];
    }
    out.push_str(rest);
    out
}

/// A ticket file's text with `old` replaced by `new` in the quoted entries of
/// its front matter's `blocked_by` array, which may span lines.
pub fn rewrite_blocked_by(text: &str, old: &str, new: &str) -> String {
    let quoted_old = format!("\"{old}\"");
    let quoted_new = format!("\"{new}\"");
    let mut in_front_matter = false;
    let mut in_array = false;
    let mut seen_open = false;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_end();
        if trimmed == "+++" {
            if seen_open {
                in_front_matter = false;
            } else {
                in_front_matter = true;
                seen_open = true;
            }
        }
        if in_front_matter && trimmed.starts_with("blocked_by") {
            in_array = true;
        }
        if in_array {
            out.push_str(&line.replace(&quoted_old, &quoted_new));
            if line.contains(']') {
                in_array = false;
            }
        } else {
            out.push_str(line);
        }
    }
    out
}

/// A plan's text with each `ticket: <old_key>` line naming `new_key`: only
/// an exact key, less a trailing ` #` comment and the quotes around it.
pub fn rewrite_plan_keys(text: &str, old_key: &str, new_key: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        match line.strip_prefix("ticket:") {
            Some(setting) => {
                let body = setting.split(" #").next().unwrap_or(setting);
                let named = body.trim_matches(['\r', '\n', ' ', '"', '\'']);
                if named == old_key {
                    out.push_str(&line.replacen(old_key, new_key, 1));
                } else {
                    out.push_str(line);
                }
            }
            None => out.push_str(line),
        }
    }
    out
}

/// What a person does to carry a pushed branch of the old stem to the new
/// one. GitHub closes a pull request whose head branch is renamed, so the
/// recipe opens a replacement and closes the old one; nothing here runs.
pub fn migration_recipe(slug: &str, old: &str, new: &str, remote: &str) -> String {
    let old_branch = format!("prog/{slug}/{old}");
    let new_branch = format!("prog/{slug}/{new}");
    format!(
        "branch {old_branch} exists. Renaming a branch on GitHub closes its open pull request, so move the work to a new branch and a replacement PR:\n  git branch {new_branch} {old_branch}\n  git push {remote} {new_branch}\n  gh pr create --head {new_branch} --title \"<same title>\" --body \"Replaces #<old PR number>\"\n  gh pr close <old PR number> --comment \"Replaced by the PR for {new_branch}\"\n  git push {remote} --delete {old_branch}\n  git branch -D {old_branch}\ngreenlift changed no branch and no pull request; plans on other checkouts that name {old} keep it until you rewrite them there."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_mention_of_the_stem_is_replaced() {
        assert_eq!(
            replace_stem(
                "see f1-foo, f1-foo.md and f1-foo-bar and xf1-foo",
                "f1-foo",
                "amber-otter-foo"
            ),
            "see amber-otter-foo, amber-otter-foo.md and f1-foo-bar and xf1-foo"
        );
    }

    #[test]
    fn blocked_by_entries_change_in_one_line_or_many() {
        let one = "+++\nblocked_by = [\"f1-a\", \"f2-b\"]\n+++\n# f1-a\n";
        assert_eq!(
            rewrite_blocked_by(one, "f1-a", "bold-fox-a"),
            "+++\nblocked_by = [\"bold-fox-a\", \"f2-b\"]\n+++\n# f1-a\n"
        );
        let many = "+++\nblocked_by = [\n  \"f1-a\",\n]\nstatus = \"f1-a\"\n+++\n";
        assert_eq!(
            rewrite_blocked_by(many, "f1-a", "bold-fox-a"),
            "+++\nblocked_by = [\n  \"bold-fox-a\",\n]\nstatus = \"f1-a\"\n+++\n"
        );
    }

    #[test]
    fn only_an_exact_ticket_key_in_a_plan_is_rewritten() {
        let plan =
            "ticket: greenlift:demo/f1-a # why\nbranch: x\nticket: greenlift:demo/f1-a-more\n";
        assert_eq!(
            rewrite_plan_keys(plan, "greenlift:demo/f1-a", "greenlift:demo/bold-fox-a"),
            "ticket: greenlift:demo/bold-fox-a # why\nbranch: x\nticket: greenlift:demo/f1-a-more\n"
        );
    }

    #[test]
    fn the_recipe_names_both_branches_and_the_remote() {
        let recipe = migration_recipe("demo", "f1-a", "bold-fox-a", "origin");
        assert!(recipe.contains("git push origin prog/demo/bold-fox-a"));
        assert!(recipe.contains("gh pr close"));
        assert!(recipe.contains("closes its open pull request"));
    }
}
