#!/usr/bin/env python3
"""Writes the website into a folder, ready to upload. French at the start, English in en/.

    site/build.py out-folder TekaDrop-x.y.z-setup.exe TekaDrop-x.y.z.apk
"""
import hashlib
import json
import shutil
import sys
from html import escape
from pathlib import Path

HERE = Path(__file__).resolve().parent
VERSION = json.loads((HERE.parent / "package.json").read_text())["version"]

FR = dict(
    lang="fr", other="en/index.html", otherName="English", privacy="confidentialite.html", root="",
    title="TekaDrop : du téléphone au PC, directement",
    about="Application gratuite pour Windows et Android. Photos, dossiers, texte copié et notes passent d’un appareil à l’autre par votre Wi-Fi, sans compte ni serveur.",
    jump="Télécharger", h1="Du téléphone au PC, directement.",
    lead="TekaDrop envoie photos, dossiers et textes copiés d’un de vos appareils à l’autre, par votre Wi-Fi. Sans câble, sans compte, sans cloud.",
    win="Télécharger pour Windows", droid="Télécharger pour Android", winFor="Windows 10 et 11", droidFor="Android 8 ou plus récent",
    fine="Gratuit, en français et en anglais.", mb="Mo",
    altPc="TekaDrop sur le PC reçoit une vidéo de 1,4 Go du téléphone", altPhone="Le même envoi vu sur le téléphone",
    does="Ce qui passe d’un appareil à l’autre",
    items=[
        ("Photos et vidéos", "Depuis la galerie, touchez Partager puis TekaDrop. La qualité ne change pas et il n’y a pas de limite de taille."),
        ("Dossiers entiers", "Des centaines de fichiers d’un coup. Les sous-dossiers restent en place."),
        ("Ce que vous copiez", "Copiez un texte ou une capture sur le PC, collez sur le téléphone. Vous choisissez quand l’activer, et avec quels appareils."),
        ("Notes et liens", "Envoyez-vous une adresse ou une idée. Elle attend si l’autre appareil est éteint."),
        ("Même si le Wi-Fi coupe", "L’envoi reprend là où il s’était arrêté si la connexion revient dans les 15 minutes."),
    ],
    pair="Relier les deux appareils",
    steps=[
        ("Installez TekaDrop", "Sur le PC et sur le téléphone, connectés au même réseau Wi-Fi."),
        ("Affichez le code", "Sur le PC : Appareils, puis Associer un appareil."),
        ("Scannez-le", "Avec TekaDrop sur le téléphone. Confirmez sur le PC : c’est fait une fois pour toutes."),
    ],
    safe="Vos fichiers restent chez vous",
    safeLead="Vos appareils se parlent directement. Il n’y a pas de serveur TekaDrop entre eux.",
    points=["Aucun compte à créer, aucune publicité, aucun suivi.", "Chiffré pendant le trajet, et vérifié à l’arrivée.",
            "Seuls les appareils que vous avez associés peuvent vous envoyer quelque chose.", "Rien n’est enregistré avant que vous disiez oui, sauf si vous choisissez de tout accepter d’un appareil."],
    more="Lire la politique de confidentialité",
    before="À savoir avant d’installer",
    faq=[
        ("Windows affiche « Windows a protégé votre ordinateur »", "TekaDrop est nouveau et n’a pas encore de signature payante. Windows prévient donc que l’éditeur est inconnu. Téléchargez-le seulement depuis ce site, puis cliquez sur Informations complémentaires et Exécuter quand même. Pour vérifier le fichier, comparez son empreinte plus bas."),
        ("Android demande une autorisation pour installer", "TekaDrop ne vient pas du Play Store. Android demande d’autoriser votre navigateur à installer des applications. Vous pouvez retirer cette autorisation juste après."),
        ("Les deux appareils doivent-ils être sur le même Wi-Fi ?", "Oui. L’envoi entre deux réseaux différents n’existe pas encore."),
        ("Et du téléphone vers le PC pour le texte copié ?", "Android ne laisse aucune application lire le presse-papiers en arrière-plan. Copiez, puis ouvrez TekaDrop ou touchez Envoyer le presse-papiers dans sa notification."),
        ("Le téléphone se déconnecte après un moment", "Certains téléphones arrêtent les applications pour économiser la batterie. Dans les réglages Android, ouvrez Applications, TekaDrop, Batterie, et choisissez Sans restriction."),
        ("Est-ce que ça marche sur iPhone ou Mac ?", "Pas encore. TekaDrop existe pour Windows et Android."),
        ("Est-ce terminé ?", "TekaDrop est une version d’essai avancée. Il n’a pas encore été contrôlé par un expert en sécurité indépendant. Gardez toujours une copie de vos fichiers importants."),
    ],
    files="Télécharger", check="Empreinte SHA-256", winNote="Ouvrez le fichier et suivez l’installation.", droidNote="Ouvrez le fichier sur le téléphone.",
    help="Soutenir TekaDrop", helpText="TekaDrop est gratuit et le restera pour tout ce qu’il fait aujourd’hui. S’il vous est utile, vous pouvez aider son développeur avec un petit don. Rien n’est verrouillé si vous ne donnez pas.",
    give="Faire un don", abroad="Depuis l’étranger", also="Du même développeur :", priv="Confidentialité", back="Retour à l’accueil",
)
EN = dict(
    lang="en", other="../index.html", otherName="Français", privacy="privacy.html", root="../",
    title="TekaDrop: from your phone to your PC, directly",
    about="Free app for Windows and Android. Photos, folders, copied text and notes go from one device to the other over your Wi-Fi, with no account and no server.",
    jump="Download", h1="From your phone to your PC, directly.",
    lead="TekaDrop sends photos, folders and copied text from one of your devices to the other, over your own Wi-Fi. No cable, no account, no cloud.",
    win="Download for Windows", droid="Download for Android", winFor="Windows 10 and 11", droidFor="Android 8 or newer",
    fine="Free, in English and French.", mb="MB",
    altPc="TekaDrop on the PC receives a 1.4 GB video from the phone", altPhone="The same transfer seen on the phone",
    does="What goes from one device to the other",
    items=[
        ("Photos and videos", "In your gallery, tap Share, then TekaDrop. Quality stays the same and there is no size limit."),
        ("Whole folders", "Hundreds of files at once. Folders inside them stay in place."),
        ("What you copy", "Copy text or a screenshot on the PC, paste it on the phone. You choose when to turn this on, and for which devices."),
        ("Notes and links", "Send yourself an address or an idea. It waits if the other device is off."),
        ("Even if the Wi-Fi drops", "A transfer goes on where it stopped if the connection is back within 15 minutes."),
    ],
    pair="Connect your two devices",
    steps=[
        ("Install TekaDrop", "On the PC and on the phone, both on the same Wi-Fi network."),
        ("Show the code", "On the PC: Devices, then Pair a device."),
        ("Scan it", "With TekaDrop on the phone. Confirm on the PC, and it is done for good."),
    ],
    safe="Your files stay with you",
    safeLead="Your devices talk to each other directly. There is no TekaDrop server between them.",
    points=["No account to create, no ads, no tracking.", "Encrypted on the way, and checked on arrival.",
            "Only devices you have paired can send you anything.", "Nothing is saved before you say yes, unless you choose to accept everything from a device."],
    more="Read the privacy policy",
    before="Good to know before you install",
    faq=[
        ("Windows says “Windows protected your PC”", "TekaDrop is new and has no paid signature yet, so Windows warns that the publisher is unknown. Download it only from this site, then click More info and Run anyway. To check the file, compare its fingerprint below."),
        ("Android asks for permission to install", "TekaDrop does not come from the Play Store. Android asks you to allow your browser to install apps. You can take that permission back right after."),
        ("Do both devices need the same Wi-Fi?", "Yes. Sending between two different networks does not exist yet."),
        ("What about copied text from the phone to the PC?", "Android lets no app read the clipboard in the background. Copy, then open TekaDrop or tap Send clipboard in its notification."),
        ("The phone disconnects after a while", "Some phones stop apps to save battery. In the Android settings, open Apps, TekaDrop, Battery, and choose Unrestricted."),
        ("Does it work on iPhone or Mac?", "Not yet. TekaDrop is for Windows and Android."),
        ("Is it finished?", "TekaDrop is an advanced trial version. No independent security expert has reviewed it yet. Always keep a copy of important files."),
    ],
    files="Download", check="SHA-256 fingerprint", winNote="Open the file and follow the installer.", droidNote="Open the file on the phone.",
    help="Support TekaDrop", helpText="TekaDrop is free, and everything it does today will stay free. If it is useful to you, you can help its developer with a small donation. Nothing is locked if you do not give.",
    give="Donate", abroad="From another country", also="From the same developer:", priv="Privacy", back="Back to the start page",
)
LOGO = '<svg width="30" height="30" viewBox="180 180 664 664" fill="none" aria-hidden="true"><path d="M292 292H732" stroke="#82c0fa" stroke-width="120" stroke-linecap="round"/><path d="M512 404C564 500 660 574 660 684A148 148 0 1 1 364 684C364 574 460 500 512 404Z" fill="#ffaa85"/></svg>'


def head(t, title, about):
    r = t["root"]
    return f'''<!DOCTYPE html>
<html lang="{t["lang"]}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{escape(title)}</title>
<meta name="description" content="{escape(about)}">
<meta property="og:title" content="{escape(title)}">
<meta property="og:description" content="{escape(about)}">
<meta name="theme-color" content="#1a2134">
<link rel="icon" href="{r}assets/icon.svg">
<link rel="apple-touch-icon" href="{r}assets/icon-180.png">
<link rel="stylesheet" href="{r}style.css">
</head>
<body>
'''


def foot(t):
    r = t["root"]
    return f'''<footer><div class="in">
<span>TekaDrop {VERSION}</span>
<span data-if="other" hidden>{t["also"]} <a data-if="other" hidden></a></span>
<a href="{t["privacy"]}">{t["priv"]}</a>
<a data-if="email" hidden></a>
</div></footer>
<script src="{r}config.js"></script>
<script src="{r}site.js"></script>
</body>
</html>
'''


def page(t, exe, apk):
    r, e = t["root"], escape
    size = lambda f: f"{f.stat().st_size / 1e6:.1f}".replace(".", "," if t["lang"] == "fr" else ".") + " " + t["mb"]
    link = lambda f: f'{r}downloads/{f.name}'
    print_hash = lambda f: hashlib.sha256(f.read_bytes()).hexdigest()
    items = "".join(f"<div><dt>{e(a)}</dt><dd>{e(b)}</dd></div>\n" for a, b in t["items"])
    steps = "".join(f"<li><h3>{e(a)}</h3><p>{e(b)}</p></li>\n" for a, b in t["steps"])
    points = "".join(f"<li>{e(p)}</li>\n" for p in t["points"])
    faq = "".join(f"<details><summary>{e(a)}</summary><p>{e(b)}</p></details>\n" for a, b in t["faq"])
    return head(t, t["title"], t["about"]) + f'''<header class="in">
<a class="name" href="index.html">{LOGO}TekaDrop</a>
<a class="jump" href="#files">{t["jump"]}</a>
<a href="{t["other"]}" lang="{"en" if t["lang"] == "fr" else "fr"}">{t["otherName"]}</a>
</header>
<main>
<section class="hero"><div class="in">
<div>
<h1>{e(t["h1"])}</h1>
<p class="lead">{e(t["lead"])}</p>
<div class="get">
<a class="btn" href="{link(exe)}" download>{t["win"]}<small>{t["winFor"]}, {size(exe)}</small></a>
<a class="btn phone" href="{link(apk)}" download>{t["droid"]}<small>{t["droidFor"]}, {size(apk)}</small></a>
</div>
<p class="fine">{t["fine"]}</p>
</div>
<div class="stage">
<svg viewBox="0 0 1000 760" fill="none" aria-hidden="true"><path d="M872 700C872 790 700 745 560 700S300 640 300 562" stroke="#82c0fa" stroke-width="13" stroke-linecap="round"/><g class="drop"><path d="M0-34C10-16 27-2 27 18A27 27 0 1 1-27 18C-27-2-10-16 0-34Z" fill="#ffaa85" stroke="#1a2134" stroke-width="7"/></g></svg>
<img class="pc" src="{r}assets/pc-{t["lang"]}.webp" width="1120" height="740" alt="{e(t["altPc"])}">
<img class="ph" src="{r}assets/phone-{t["lang"]}.webp" width="720" height="1480" alt="{e(t["altPhone"])}">
</div>
</div></section>

<section class="does"><div class="in"><h2>{e(t["does"])}</h2><dl>
{items}</dl></div></section>

<section class="pair"><div class="in"><h2>{e(t["pair"])}</h2><ol>
{steps}</ol></div></section>

<section class="safe"><div class="in">
<div><h2>{e(t["safe"])}</h2><p class="lead" style="color:inherit">{e(t["safeLead"])}</p><p class="more"><a href="{t["privacy"]}">{t["more"]}</a></p></div>
<ul>
{points}</ul></div></section>

<section class="before"><div class="in"><h2>{e(t["before"])}</h2><div class="rows">
{faq}</div></div></section>

<section class="files" id="files"><div class="in"><h2>{t["files"]}</h2><div class="two">
<div><a class="btn" href="{link(exe)}" download>{t["win"]}<small>{t["winFor"]}, {size(exe)}</small></a><p class="note">{t["winNote"]}</p><code>{t["check"]}<br>{print_hash(exe)}</code></div>
<div><a class="btn phone" href="{link(apk)}" download>{t["droid"]}<small>{t["droidFor"]}, {size(apk)}</small></a><p class="note">{t["droidNote"]}</p><code>{t["check"]}<br>{print_hash(apk)}</code></div>
</div></div></section>

<section class="help" data-if="help" hidden><div class="in">
<div><h2>{e(t["help"])}</h2><p>{e(t["helpText"])}</p></div>
<div class="get"><a class="btn" data-if="donate" target="_blank" rel="noopener" hidden>{t["give"]}</a><a class="btn phone" data-if="abroad" target="_blank" rel="noopener" hidden>{t["abroad"]}</a></div>
</div></section>
</main>
''' + foot(t)


PRIVACY = {
    "fr": ("Politique de confidentialité de TekaDrop", "Valable à partir du 29 décembre 2026", [
        ("Ni compte, ni serveur", "Vos appareils communiquent directement entre eux sur votre réseau local. Rien n’est envoyé au développeur de TekaDrop. Il n’y a ni publicité, ni statistiques, ni suivi."),
        ("Ce qui reste sur votre appareil", "Vos notes, l’historique du presse-papiers, la liste des transferts, les noms des appareils associés et les réglages. Vous pouvez effacer ces listes dans l’application. Désinstaller l’application Android efface aussi ces données ; les fichiers reçus restent."),
        ("Ce que voient les autres appareils", "Quand TekaDrop est ouvert, il montre aux appareils du même réseau le nom que vous avez donné au vôtre et son système. Cela se désactive dans les réglages. Les fichiers, textes et notes ne vont qu’aux appareils que vous avez associés, et sont chiffrés pendant le trajet."),
        ("Presse-papiers", "Partagé seulement si vous l’activez, et seulement avec les appareils que vous choisissez."),
        ("Appareil photo (Android)", "Utilisé uniquement pour lire un code d’association. Aucune image n’est conservée ni envoyée."),
        ("Journal d’erreurs", "Un fichier sur votre appareil, sans noms de fichiers ni contenus. Il n’est jamais envoyé."),
        ("Ce site", "Il ne pose pas de cookies et ne mesure pas les visites. Son hébergeur peut noter les adresses IP pour des raisons techniques. Les dons passent par un service de paiement externe, qui a ses propres règles."),
    ], "Contact", "Ajoutez votre adresse e-mail dans config.js avant de publier cette page."),
    "en": ("TekaDrop privacy policy", "Valid from 29 December 2026", [
        ("No account, no server", "Your devices talk directly to each other on your local network. Nothing is sent to the developer of TekaDrop. There are no ads, no statistics and no tracking."),
        ("What stays on your device", "Your notes, clipboard history, list of transfers, names of paired devices and settings. You can clear these lists in the app. Uninstalling the Android app also deletes this data; received files stay."),
        ("What other devices see", "While TekaDrop is open, it shows the name you gave your device and its system to others on the same network. You can turn this off in the settings. Files, text and notes go only to devices you paired, and are encrypted on the way."),
        ("Clipboard", "Shared only if you turn it on, and only with the devices you choose."),
        ("Camera (Android)", "Used only to read a pairing code. No picture is stored or sent."),
        ("Error log", "A file on your device, without file names or contents. It is never sent."),
        ("This website", "It sets no cookies and does not count visits. Its host may note IP addresses for technical reasons. Donations go through an outside payment service with its own rules."),
    ], "Contact", "Add your email address in config.js before you publish this page."),
}


def privacy(t):
    title, date, parts, contact, warn = PRIVACY[t["lang"]]
    body = "".join(f"<h2>{escape(a)}</h2><p>{escape(b)}</p>\n" for a, b in parts)
    other = "en/privacy.html" if t["lang"] == "fr" else "../confidentialite.html"
    return head(t, title, title + ".") + f'''<header class="in"><a class="name" href="index.html">{LOGO}TekaDrop</a><a href="{other}">{t["otherName"]}</a></header>
<main class="in text"><h1>{escape(title)}</h1><p>{date}</p>
<p class="warn" data-if="noemail">{escape(warn)}</p>
{body}<div data-if="email" hidden><h2>{contact}</h2><p><a data-if="email" hidden></a></p></div>
<p style="margin-top:40px"><a href="index.html">{t["back"]}</a></p></main>
''' + foot(t)


def main():
    out, exe, apk = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
    if any(VERSION not in f.name for f in (exe, apk)):
        sys.exit(f"these files are not version {VERSION}")
    shutil.rmtree(out, ignore_errors=True)
    (out / "en").mkdir(parents=True)
    (out / "downloads").mkdir()
    shutil.copytree(HERE / "assets", out / "assets")
    for name in ("style.css", "config.js", "site.js"):
        shutil.copy(HERE / name, out / name)
    for f in (exe, apk):
        shutil.copy(f, out / "downloads" / f.name)
    (out / "index.html").write_text(page(FR, exe, apk))
    (out / "confidentialite.html").write_text(privacy(FR))
    (out / "en/index.html").write_text(page(EN, exe, apk))
    (out / "en/privacy.html").write_text(privacy(EN))


main()
