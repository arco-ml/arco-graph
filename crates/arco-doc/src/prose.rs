use arco_core::Claim;

use crate::extract::{claim, entity};

/// Extracts typed relations only from affirmative technical prose with named endpoints.
pub(crate) fn extract(text: &str, segment: u32, claims: &mut Vec<Claim>) {
    let lines: Vec<_> = text.lines().collect();
    for paragraph in lines.split(|line| line.trim().is_empty()) {
        let words: Vec<_> = paragraph
            .iter()
            .flat_map(|line| line.split_whitespace())
            .collect();
        let mut previous_class = None;
        for sentence in words.split_inclusive(|word| word.ends_with(['.', '!', '?'])) {
            let tokens: Vec<_> = sentence.iter().map(|word| clean(word)).collect();
            if sentence.last().is_some_and(|word| word.ends_with('?'))
                || tokens.iter().any(|word| {
                    ["if", "whether", "unless", "se", "qualora"]
                        .iter()
                        .any(|marker| word.eq_ignore_ascii_case(marker))
                })
            {
                previous_class = None;
                continue;
            }
            for (index, _) in tokens.iter().enumerate() {
                match &tokens[index..] {
                    [
                        "in",
                        "the",
                        view,
                        "binds",
                        "to",
                        "the",
                        command,
                        "in",
                        "the",
                        owner,
                        "class",
                        ..,
                    ] => {
                        command_binding(view, command, owner, segment, claims);
                    }
                    [
                        "nella",
                        view,
                        "si",
                        "collega",
                        "al",
                        "comando",
                        command,
                        "della",
                        "classe",
                        owner,
                        ..,
                    ] => {
                        command_binding(view, command, owner, segment, claims);
                    }
                    [
                        view,
                        "uses",
                        "the",
                        behavior,
                        "to",
                        "execute",
                        "the",
                        command,
                        ..,
                    ] if named(view, "View")
                        && named(behavior, "Behavior")
                        && named(command, "Command") =>
                    {
                        claims.push(claim(
                            entity("view", *view),
                            "usa_behavior",
                            entity("behavior", *behavior),
                            segment,
                        ));
                    }
                    [
                        view,
                        "control",
                        "binds",
                        "to",
                        "the",
                        property,
                        "property",
                        "of",
                        "the",
                        owner,
                        "class",
                        ..,
                    ] if identifier(view) && identifier(property) && named(owner, "ViewModel") => {
                        claims.push(claim(
                            entity("class", *owner),
                            "definisce_proprieta",
                            entity("property", format!("{owner}.{property}")),
                            segment,
                        ));
                    }
                    [
                        class,
                        "class",
                        "implements",
                        "the",
                        interface,
                        "interface",
                        ..,
                    ]
                    | [
                        "classe",
                        class,
                        "implementa",
                        "l'interfaccia" | "l’interfaccia",
                        interface,
                        ..,
                    ] => {
                        let subject = match *class {
                            "This" if index == 0 => previous_class,
                            "The" | "This" | "That" | "Another" | "Each" | "Any" => None,
                            class => identifier(class).then_some(class),
                        };
                        if let Some(subject) = subject
                            && interface.strip_prefix('I').is_some_and(identifier)
                        {
                            claims.push(claim(
                                entity("class", subject),
                                "implementa_interfaccia",
                                entity("interface", *interface),
                                segment,
                            ));
                        }
                    }
                    _ => {}
                }
            }
            previous_class = antecedent(&tokens);
        }
    }
}

fn clean(word: &str) -> &str {
    word.trim_matches(|ch: char| {
        matches!(
            ch,
            '.' | ',' | ';' | ':' | '!' | '?' | '(' | ')' | '`' | '*' | '“' | '”' | '"'
        )
    })
}

fn identifier(word: &str) -> bool {
    let mut bytes = word.bytes();
    bytes.next().is_some_and(|ch| ch.is_ascii_uppercase())
        && bytes.all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
        && word.bytes().any(|ch| ch.is_ascii_lowercase())
}

fn named(word: &str, suffix: &str) -> bool {
    word.strip_suffix(suffix)
        .is_some_and(|prefix| !prefix.is_empty())
        && identifier(word)
}

fn antecedent<'a>(words: &[&'a str]) -> Option<&'a str> {
    let mut names = words
        .windows(2)
        .filter_map(|pair| (pair[1] == "class" && identifier(pair[0])).then_some(pair[0]));
    let name = names.next()?;
    if names.next().is_some() {
        return None;
    }
    words
        .windows(4)
        .any(|window| window == ["uses", "the", name, "class"])
        .then_some(name)
}

fn command_binding(view: &str, command: &str, owner: &str, segment: u32, claims: &mut Vec<Claim>) {
    if !named(view, "View") || !named(owner, "ViewModel") || !named(command, "Command") {
        return;
    }
    let target = entity("command", format!("{owner}.{command}"));
    claims.push(claim(
        entity("view", view),
        "collega_comando",
        target.clone(),
        segment,
    ));
    claims.push(claim(
        entity("class", owner),
        "definisce_comando",
        target,
        segment,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prose_uses_named_endpoints_without_resolving_ambiguous_references() {
        let mut claims = Vec::new();
        extract(
            "The example shows how a Grid in the LoginView binds to the RegisterCommand in the\nLoginViewModel class by using a TapGestureRecognizer instance.\n\nThe app uses the MauiNavigationService class to provide navigation. This class implements the INavigationService interface.\n\nLa classe SettingsService implementa l’interfaccia ISettingsService.",
            8,
            &mut claims,
        );
        let edges: Vec<_> = claims
            .iter()
            .map(|c| {
                (
                    c.subject.name.as_str(),
                    c.predicate.as_str(),
                    c.object.name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            edges,
            vec![
                (
                    "LoginView",
                    "collega_comando",
                    "LoginViewModel.RegisterCommand"
                ),
                (
                    "LoginViewModel",
                    "definisce_comando",
                    "LoginViewModel.RegisterCommand"
                ),
                (
                    "MauiNavigationService",
                    "implementa_interfaccia",
                    "INavigationService"
                ),
                (
                    "SettingsService",
                    "implementa_interfaccia",
                    "ISettingsService"
                ),
            ]
        );
        assert!(claims.iter().all(|c| c.segment == 8));
        claims.clear();
        extract(
            "If the MockService class implements the ISettingsService interface, run the test. Does the MockService class implement the ISettingsService interface? The app uses the MockService class and the OtherService class. This class implements the ISettingsService interface.\n\nThis class implements the ISettingsService interface. The class implements the ISettingsService interface. The example shows how a Grid in the LoginView binds to the RegisterCommand.",
            8,
            &mut claims,
        );
        assert!(claims.is_empty());
    }
}
