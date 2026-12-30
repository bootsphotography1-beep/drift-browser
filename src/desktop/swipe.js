(x, y) => {
  let node = document.elementFromPoint(x, y);
  if (!node) return false;
  // Reserve the whole gesture for a scroller, even at either boundary.
  for (; node; node = node.parentElement) {
    if (node.matches("iframe,video,canvas,textarea,select,input[type=range]") || node.isContentEditable || node.shadowRoot) return false;
    if (node.scrollWidth <= node.clientWidth + 1) continue;
    // The scenery deliberately extends past the clipped chrome viewport.
    // Its extra pixels aren't a horizontal scroll range.
    const overflow = getComputedStyle(node).overflowX;
    if (/auto|scroll|overlay/.test(overflow) ||
        (node === document.scrollingElement && overflow === "visible")) return false;
  }
  return true;
}
