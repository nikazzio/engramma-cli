---
hide:
  - navigation
  - toc
  - path
---

# Engramma

<div class="eng-home" markdown="1">

<section class="eng-hero" markdown="1">
<div class="eng-hero__title" markdown="1">
<p class="eng-eyebrow">Agent context, kept in Git</p>
<h2>Your context,<br>on every computer.</h2>
</div>
<div class="eng-hero__side" markdown="1">

Engramma keeps agent instructions, notes, skills, and Claude Code memory in a private Git archive. It links them into your projects on every Linux or WSL machine, and lets you preview changes before syncing.

[Get started](getting-started.md){ .eng-btn .eng-btn--primary }
[Read the docs →](concepts.md){ .eng-btn }

<p class="eng-meta">Linux and WSL · Claude Code, Codex, GitHub Copilot CLI</p>

</div>
</section>

<div class="eng-install" markdown="1">

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
```

<p class="eng-meta">Want to look first? <code>~/.local/share/engramma/program/scripts/demo.sh</code> runs a full sync with fake data in a temporary directory.</p>

</div>

<figure class="eng-window">
  <div class="eng-window__bar"><span></span><span></span><span></span><b>studio · switching computers</b></div>
  <video id="terminal-demo" controls playsinline preload="none" poster="assets/engramma-demo.png" width="1200" height="580" aria-label="Preview a note, retry a rejected push, and compare the project with its remote">
    <source src="assets/engramma-demo.mp4" type="video/mp4">
    <a href="assets/engramma-demo.mp4">Watch the terminal demo</a>
  </video>
  <figcaption class="eng-chapters" aria-label="Demo chapters">
    <a href="assets/engramma-demo.mp4#t=0">Preview a note</a>
    <a href="assets/engramma-demo.mp4#t=4">Push rejected</a>
    <a href="assets/engramma-demo.mp4#t=8">Retry delivery</a>
    <a href="assets/engramma-demo.mp4#t=12">Check before leaving</a>
  </figcaption>
</figure>

<div class="eng-features" markdown="1">

<div markdown="1">
<p class="eng-eyebrow">Preview</p>

**See it before it happens.** Run any sync or setup with `--dry-run` first: it shows the planned changes. Use `eng diff studio` to see which archive files would move.
</div>

<div markdown="1">
<p class="eng-eyebrow">Sync</p>

**One archive, every machine.** `eng save` sends your notes and skills. `eng sync` brings them to the next computer.
</div>

<div markdown="1">
<p class="eng-eyebrow">Memory</p>

**Claude remembers across computers.** Optional memory sync through the same private archive.
</div>

<div markdown="1">
<p class="eng-eyebrow">Safe</p>

**Before switching computers**, use `eng status --browse` to inspect local branches and commits. Retry pending archive pushes with `eng save studio`.
</div>

</div>

<nav class="eng-links" markdown="1">
[Quickstart](getting-started.md) · [Sync across computers](multi-computer.md) · [Agents](agents.md) · [Commands](commands.md) · [Troubleshooting](troubleshooting.md) · [FAQ](faq.md)
</nav>

</div>
