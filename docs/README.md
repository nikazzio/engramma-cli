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

Engramma keeps agent instructions, notes, skills, and Claude Code memory in a private Git archive. It links them into your projects on every Linux or WSL machine, and shows a preview before it changes anything.

[Get started](getting-started.md){ .eng-btn .eng-btn--primary }
[Read the docs →](concepts.md){ .eng-btn }

<p class="eng-meta">Linux and WSL · Claude Code, Codex, GitHub Copilot CLI</p>

</div>
</section>

<div class="eng-install" markdown="1">

```bash
git clone https://github.com/nikazzio/engramma-cli.git ~/engramma-cli
~/engramma-cli/bin/sync.sh setup --wizard
```

<p class="eng-meta">Want to look first? <code>~/engramma-cli/scripts/demo.sh</code> runs a full sync with fake data in a temporary directory.</p>

</div>

<figure class="eng-window">
  <div class="eng-window__bar"><span></span><span></span><span></span><b>eng sync studio</b></div>
  <video id="terminal-demo" controls playsinline preload="none" poster="assets/engramma-demo.png" width="1200" height="560" aria-label="Preview, sync, failed push and retry on a sample workspace">
    <source src="assets/engramma-demo.mp4" type="video/mp4">
    <a href="assets/engramma-demo.mp4">Watch the terminal demo</a>
  </video>
  <figcaption class="eng-chapters" aria-label="Demo chapters">
    <a href="assets/engramma-demo.mp4#t=0">Preview</a>
    <a href="assets/engramma-demo.mp4#t=4.75">Sync</a>
    <a href="assets/engramma-demo.mp4#t=10.5">Push rejected</a>
    <a href="assets/engramma-demo.mp4#t=18.75">Retry</a>
  </figcaption>
</figure>

<div class="eng-features" markdown="1">

<div markdown="1">
<p class="eng-eyebrow">Preview</p>

**See it before it happens.** Run any sync or setup with `--dry-run` first: it lists the changes and writes nothing.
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

**Your edits stay yours.** Divergent copies are kept, not overwritten. The next save retries a failed push.
</div>

</div>

<nav class="eng-links" markdown="1">
[Quickstart](getting-started.md) · [Sync across computers](multi-computer.md) · [Agents](agents.md) · [Commands](commands.md) · [Troubleshooting](troubleshooting.md) · [FAQ](faq.md)
</nav>

</div>
