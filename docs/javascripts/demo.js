const demo = document.getElementById("terminal-demo");
if (demo) {
  for (const chapter of document.querySelectorAll(".eng-chapters a")) {
    chapter.addEventListener("click", (event) => {
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      demo.currentTime = Number(chapter.hash.slice(3));
      demo.play().catch(() => demo.focus());
    });
  }
}
