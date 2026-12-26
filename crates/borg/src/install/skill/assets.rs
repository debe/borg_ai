//! Bundled skill templates, their exact feature variants, and recognized retired bytes.

use std::borrow::Cow;

use crate::evolution::Features;

/// The skill's templates, relative to its directory. Installable text comes from [`rendered`].
pub const FILES: [(&str, &str); 8] = [
    ("SKILL.md", include_str!("../../../assets/skills/borg/SKILL.md")),
    ("references/collectives.md", include_str!("../../../assets/skills/borg/references/collectives.md")),
    ("references/erase.md", include_str!("../../../assets/skills/borg/references/erase.md")),
    ("references/hand-over.md", include_str!("../../../assets/skills/borg/references/hand-over.md")),
    ("references/handoff.md", include_str!("../../../assets/skills/borg/references/handoff.md")),
    ("references/team.md", include_str!("../../../assets/skills/borg/references/team.md")),
    ("references/vectors.md", include_str!("../../../assets/skills/borg/references/vectors.md")),
    ("references/troubleshooting.md", include_str!("../../../assets/skills/borg/references/troubleshooting.md")),
];

/// Exact older copies, identified by BLAKE3. Includes the original pre-selection skill shipped
/// from the release tree and from this checkout, not arbitrary local edits.
const RETIRED: &[(&str, &[&str])] = &[
    (
        "SKILL.md",
        &[
            "8d9ae28b8cb08143e43b94207a603e378b46063d668b9cb425ed7d5a9e1bb9c9",
            "bf4a8429207643826cf1b9786581370318a87f14b1441fb86bda483d4e6edc81",
            // 0.17.0, one per selection of features.
            "41bec1e3a43001c930a9dc4c8af423f56002027b27681d1005d9a858023ec980",
            "530f83d8adb1b2228cd10a10344de1dca19b4ec40cb23161e366997f13464702",
            "dbb3498382e396a9c4472e79eb44954f95b8f0bc146f687863c2f22e29ad7e4c",
            "0184f1f298a77be80793522fdc98e10d51aa282c0d7c68a7ba418a440213fe9d",
            "701b4448cbe02438f1b8a3026fc6c3c78f2e00039ae07efb477d9b560b9ca90f",
            "98e82d72dea5412f4a3732f251032dd69e3b7732fd515cc26c99defbb7cc13fc",
            "25e5f44d3e1d8b4244fda23422d40b0fd2024f66bede051749686caed7047b6e",
            "20635ee9cff4f9ed735612c8d6f54e7aea845e5b63cb11a4a634982373df00eb",
            // 0.17.1, for the selections with scheduling.
            "adfb6e72daad9578f9d9dee5aae2f5551b670771f7df9e880d086c4e103d73fa",
            "d09c66595f93c83d24bce052a75a3e77af4d124a953fada0c64af2defac5b84a",
            "d25988cd83bd2bd73e6886bec937b83d16d3cf8773d2a542b27beb4e696ea2eb",
            "f423daed5d0b9aff440a412ddde29381aa34d6e42d982484f1f67f4f23655bf1",
        ],
    ),
    (
        "references/collectives.md",
        &[
            "ad5a994e3f17d6439c7e6e95f6aa0ce4b45a0f0a58227e8e1e44a95a2e7dcf9a",
            // 0.17.0 and 0.17.1, one per text that a selection gives.
            "01c72ea7a7a77705392dffbc9f5feb103eedddd4250997e99c274d62272051a3",
            "08cc01dcccffa219cf8f1178e956392b7d189a00a302f8d5563342f1310c4e8a",
        ],
    ),
    (
        "references/handoff.md",
        &["f6f66d76baa661fe99d1c48eb2770b799105f8b5245caa1257fc8ff01514ba75", "8204315f5d621e2576767e94d273453ee7d684425f7b6b41a40bfe29c7c91b6b"],
    ),
    ("references/team.md", &["dff8a4c8e998716f4b63eac869fb5b59b8f9c55abe5f5dc327c795746827c1bf"]),
    ("references/vectors.md", &["43a13ef68771fde0c5222e55caa61be3b29ee40ee00979ea69717a3cafd833fc"]),
    (
        "references/troubleshooting.md",
        &[
            "94264c99371d9c6dcf80e29990822e8832d49d58b532b9106c82fa9ae1a217ae",
            // 0.17.0 and 0.17.1, one per text that a selection gives.
            "269e90bb47fba018acdf736ae12b6df3a3f97dbc1df98dc761f2994078b812df",
            "9231cc82285794c11d781ce80a13c22e2e59a5a05ad652f485eaef2eb9874103",
            "b8f45038ef05c979ec1e4cd2e937636a5f0e62a5959e7a7040da23a59a8d0b81",
            "c224056bb5be91b4b1a19a9ce43220b13eb12c1363f2d805ac101ab9b03b2f7f",
        ],
    ),
    (
        "references/hive.md",
        &[
            "e489258ae65ce54c7b30b8d30e18754424946420a39cb03e45daa1cadb602380",
            "e5f0eff3bddbfc883290fbefc781bcee3286562f06d95a64496514c97b686d94",
            "c305e7b93c700d7f38c9b7968116fc4ece56a4f5b2f05f6bc47dadeecab84741",
            "15f4dc8013f7584988d7ce035af1589917ad9e2b52f744792b5a42973f41c939",
            "d11ef6672729f9d669a708e7439ef653da14eed88e908dcaed7d2dbb94e65fbb",
            "23e607385e63f7b202e6bebf3dc8617023ec632f88958073354e9d6c0629be10",
        ],
    ),
];

const MARKER: &str = "<!-- borg:";

pub(super) type Asset = (&'static str, Option<&'static str>);

pub(super) fn entries() -> impl Iterator<Item = Asset> {
    let bundled = FILES.iter().map(|&(rel, text)| (rel, Some(text)));
    let gone = RETIRED.iter().filter(|(rel, _)| !FILES.iter().any(|(file, _)| file == rel)).map(|&(rel, _)| (rel, None));
    bundled.chain(gone)
}

pub(super) fn enabled(rel: &str, features: Features) -> bool {
    match rel {
        "references/handoff.md" => features.messaging,
        "references/hand-over.md" | "references/vectors.md" => features.learning,
        _ => true,
    }
}

fn kept_lines(text: &str, features: Features) -> impl Iterator<Item = &str> {
    let mut keep = true;
    text.split_inclusive('\n').filter(move |line| {
        let marker = line.trim().strip_prefix(MARKER).and_then(|s| s.strip_suffix(" -->"));
        keep = match marker {
            Some("messaging") => features.messaging,
            Some("learning") => features.learning,
            Some("scheduling") => features.scheduling,
            Some("end") => true,
            _ => return keep,
        };
        false
    })
}

pub(super) fn render(text: &str, features: Features) -> Cow<'_, str> {
    if !text.contains(MARKER) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for line in kept_lines(text, features) {
        out.push_str(line);
    }
    Cow::Owned(out)
}

/// The files and exact bytes installed for this selection.
#[must_use]
pub fn rendered(features: Features) -> Vec<(&'static str, Cow<'static, str>)> {
    FILES.iter().filter(|(rel, _)| enabled(rel, features)).map(|&(rel, text)| (rel, render(text, features))).collect()
}

pub(super) fn matches_render(text: &str, installed: &str, features: Features) -> bool {
    if text.contains(MARKER) { matches_lines(text, installed, features) } else { text == installed }
}

fn matches_lines(text: &str, installed: &str, features: Features) -> bool {
    kept_lines(text, features).eq(installed.split_inclusive('\n'))
}

pub(super) fn variants() -> impl Iterator<Item = Features> {
    [false, true].into_iter().flat_map(|messaging| {
        [false, true].into_iter().flat_map(move |learning| [false, true].into_iter().map(move |scheduling| Features { messaging, learning, scheduling }))
    })
}

pub(super) fn owned((rel, source): Asset, text: &str) -> bool {
    if let Some(source) = source {
        let bundled = if source.contains(MARKER) { variants().filter(|&f| enabled(rel, f)).any(|f| matches_lines(source, text, f)) } else { source == text };
        if bundled {
            return true;
        }
    }
    RETIRED.iter().any(|(name, hashes)| *name == rel && hashes.contains(&blake3::hash(text.as_bytes()).to_hex().as_str()))
}
