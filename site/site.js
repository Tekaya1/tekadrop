// Shows what is filled in in config.js. Only https addresses are accepted.
{
  const config = window.TEKADROP ?? {};
  const web = (value) => (/^https:\/\/\S+$/.test(value ?? "") ? value : null);
  const show = (id, href, text) => {
    for (const element of document.querySelectorAll(`[data-if="${id}"]`)) {
      element.hidden = !href;
      if (!href || element.tagName !== "A") continue;
      element.href = href;
      if (text) element.textContent = text;
    }
  };
  const mail = /^[^\s@]+@[^\s@]+$/.test(config.email ?? "") ? config.email : null;
  show("donate", web(config.donate));
  show("abroad", web(config.donateAbroad));
  show("help", web(config.donate) ?? web(config.donateAbroad));
  show("email", mail && `mailto:${mail}`, mail);
  show("other", config.otherName && web(config.otherLink), config.otherName);
  for (const element of document.querySelectorAll("[data-if=noemail]")) element.hidden = Boolean(mail);
}
