(on => {
  // Runs in a page while a divider or a tab is dragged across it. No text gets
  // marked, and what the page had set is put back afterwards.
  const key = Symbol.for("floe.hold"), root = document.documentElement;
  document[key]?.();
  delete document[key];
  if (!on || !root) return;
  const stop = e => e.preventDefault();
  const names = ["user-select", "-webkit-user-select"];
  const was = names.map(n => [n, root.style.getPropertyValue(n), root.style.getPropertyPriority(n)]);
  for (const n of names) root.style.setProperty(n, "none", "important");
  document.addEventListener("selectstart", stop, true);
  document[key] = () => {
    document.removeEventListener("selectstart", stop, true);
    for (const [n, value, priority] of was) root.style.setProperty(n, value, priority);
  };
})
