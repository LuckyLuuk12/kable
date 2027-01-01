const ALLOWED_TAGS = new Set(
  "a b blockquote br code del details div em h1 h2 h3 h4 h5 h6 hr i img kbd li ol p pre s small span strong sub summary sup table tbody td th thead tr u ul".split(" "),
);

/** Removed together with their content. The content of other unknown tags is kept. */
const DROPPED_TAGS = new Set("embed iframe math noscript object script style svg template textarea title".split(" "));

const ALLOWED_ATTRIBUTES = new Set("align alt class colspan height href rowspan src start title width".split(" "));

const SAFE_URL = /^(https?|mailto):/i;
const SAFE_IMAGE = /^(https:|data:image\/)/i;

function cleanAttributes(element: Element) {
  for (const { name, value } of [...element.attributes]) {
    const isSafe = ALLOWED_ATTRIBUTES.has(name) && (name !== "href" || SAFE_URL.test(value.trim())) && (name !== "src" || SAFE_IMAGE.test(value.trim()));

    if (!isSafe) element.removeAttribute(name);
  }
}

function cleanChildren(parent: Element) {
  for (const child of [...parent.children]) {
    const tag = child.localName;

    if (DROPPED_TAGS.has(tag)) {
      child.remove();
      continue;
    }

    cleanChildren(child);

    if (ALLOWED_TAGS.has(tag)) {
      cleanAttributes(child);
    } else {
      child.replaceWith(...child.childNodes);
    }
  }
}

/**
 * Removes everything from HTML that could run code or change the app, such as scripts, event handlers and styles.
 *
 * Use this for every `{@html}` with text from outside, such as release notes.
 */
export function sanitizeHtml(html: string): string {
  const { body } = new DOMParser().parseFromString(html, "text/html");

  cleanChildren(body);

  return body.innerHTML;
}
