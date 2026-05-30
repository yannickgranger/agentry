use serde::Deserialize;

#[derive(Deserialize)]
pub struct CfdbDiff {
    pub added: Vec<DiffNode>,
    pub removed: Vec<DiffNode>,
    pub changed: Vec<DiffNode>,
}

#[derive(Deserialize)]
pub struct DiffNode {
    pub envelope: NodeEnvelope,
}

#[derive(Deserialize)]
pub struct NodeEnvelope {
    pub label: String,
    pub props: NodeProps,
}

#[derive(Deserialize)]
pub struct NodeProps {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub qname: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
}

pub struct RelocationManifest {
    pub fns: Vec<String>,
}

#[derive(PartialEq, Debug)]
pub enum EnvelopeBreach {
    RemovedOnly(String),
    AddedOnly(String),
}

#[derive(PartialEq, Debug)]
pub enum EnvelopeVerdict {
    Clean,
    OutOfEnvelope(Vec<EnvelopeBreach>),
}

pub fn certify_relocation(diff: &CfdbDiff, _manifest: &RelocationManifest) -> EnvelopeVerdict {
    let removed_fns: std::collections::HashSet<String> = diff
        .removed
        .iter()
        .filter(|n| n.envelope.label == "Item" && n.envelope.props.kind.as_deref() == Some("fn"))
        .filter_map(|n| n.envelope.props.name.clone())
        .collect();

    let added_fns: std::collections::HashSet<String> = diff
        .added
        .iter()
        .filter(|n| n.envelope.label == "Item" && n.envelope.props.kind.as_deref() == Some("fn"))
        .filter_map(|n| n.envelope.props.name.clone())
        .collect();

    let mut breaches: Vec<EnvelopeBreach> = Vec::new();

    let mut removed_only: Vec<String> = removed_fns
        .iter()
        .filter(|name| !added_fns.contains(*name))
        .cloned()
        .collect();
    removed_only.sort();
    breaches.extend(removed_only.into_iter().map(EnvelopeBreach::RemovedOnly));

    let mut added_only: Vec<String> = added_fns
        .iter()
        .filter(|name| !removed_fns.contains(*name))
        .cloned()
        .collect();
    added_only.sort();
    breaches.extend(added_only.into_iter().map(EnvelopeBreach::AddedOnly));

    if breaches.is_empty() {
        EnvelopeVerdict::Clean
    } else {
        EnvelopeVerdict::OutOfEnvelope(breaches)
    }
}
