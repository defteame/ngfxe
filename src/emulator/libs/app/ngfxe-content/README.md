<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-content

Content for the phone: a Java application, a tone, a picture, a business card or a calendar entry, recognised from its
bytes, checked with bounded parsers, matched with what the build takes, and turned into an install plan, the route and
its ordered PC operations as data. Layer `app-lib`, `no_std`; the apps' model runs its plans, and the virtual PC
(`ngfxe-pc`) carries them over the phone's own cable or infrared. The phone's firmware does the installing: nothing here
writes the phone.

- `sniff`: what of the phones' content a file is (`ngfxe-media`'s kinds, narrowed to what an install knows).
- `zip`, `midlet`: a JAR read with every size bounded (`ngfxe-zip`'s reader on a JAR's rules), and a MIDlet suite
  checked as the phone's Java manager judges it.
- `versit`: vCard and vCalendar. The pictures' and tones' headers, the manifest and the JAD are `ngfxe-media`'s.
- `plan`: files gathered into content and matched with a build's content caps (`ngfxe-desc`), the plan or a refusal in
  words.
- `install`: a plan as `ngfxe-pc` jobs, judged answer by answer.
- `drive`: a file put on a drive of the running phone's, step by step from its answers, and opened there.
- `why`: the kind of reason an install stopped for, whatever link carried it.
- `fixture` (feature `fixture`, tests only): the content the tests install, made in code, so no third-party content is
  in git.

The plans follow each build's content caps (`ngfxe-desc`), measured on its die [C] or derived from a sibling build.
Every parser is fuzzed (`ngfxe-fuzz`'s
`content` harness); the trials `tests/tests/content_plans.rs` and `content_installs.rs` hold the plans and the installs.

## Sources

The formats are read as their public specifications describe them: MIDP 1.0 (the JAR manifest and the JAD), vCard 2.1
and 3.0, and vCalendar 1.0.

Design: [content install](../../../../../docs/architecture/apps.md#content-install).
