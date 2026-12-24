// Page links in the bar ring like a plucked string.
document.querySelectorAll(".tabs a").forEach(link => {
  const make = (tag, attributes, parent) => {
    const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const name in attributes) node.setAttribute(name, attributes[name]);
    parent.append(node);
    return node;
  };
  const svg = make("svg", { viewBox: "0 0 100 8", preserveAspectRatio: "none", "aria-hidden": "true" }, link);
  const path = make("path", { d: "M0 6 H100", "vector-effect": "non-scaling-stroke" }, svg);
  let swing = 0, turn = 0;
  const ring = () => {
    swing *= .9;
    turn += 1;
    path.setAttribute("d", "M0 6 Q50 " + (6 + Math.sin(turn) * swing) + " 100 6");
    if (swing > .1) requestAnimationFrame(ring);
  };
  link.addEventListener("pointerenter", () => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const idle = swing <= .1;
    swing = 7;
    if (idle) requestAnimationFrame(ring);
  });
});
