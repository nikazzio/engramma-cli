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
<img class="eng-hero__logo" src="assets/engramma-logo.svg" width="264" height="60" alt="Engramma">
<h2>Your context,<br>on every computer.</h2>
</div>
<div class="eng-hero__side" markdown="1">

Engramma is a Rust CLI that links your projects to a private Git archive of instructions, notes, skills and optional Claude Code memory. Preview the changes, then sync your repositories in parallel.

[Get started](getting-started.md){ .eng-btn .eng-btn--primary }
[Switch from Bash →](getting-started.md#switch-from-bash-to-rust){ .eng-btn }

<p class="eng-meta">Linux &amp; WSL · x86-64 &amp; ARM64<br>Claude Code · Codex · GitHub Copilot CLI</p>

</div>
</section>

<div class="eng-install" markdown="1">

```bash
curl -fsSL https://raw.githubusercontent.com/nikazzio/engramma-cli/main/install.sh | bash
```

<p class="eng-meta">Try a sync with sample data after installation. Run <code>~/.local/share/engramma/program/scripts/demo.sh</code> in your terminal.</p>

</div>

<figure class="eng-window">
  <div class="eng-window__bar"><span></span><span></span><span></span><b>studio · switching computers</b></div>
  <video id="terminal-demo" controls playsinline preload="none" poster="assets/engramma-demo.png" width="1080" height="400" aria-label="Preview a note, retry a rejected push, and compare the project with its remote">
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
[Quickstart](getting-started.md) · [Concepts](concepts.md) · [Sync across computers](multi-computer.md) · [Agents](agents.md) · [Commands](commands.md) · [Troubleshooting](troubleshooting.md) · [FAQ](faq.md)
</nav>

</div>
