"""Load Fluent catalogues relative to the installed package."""

from pathlib import Path
import re, sys, os
from fluent.syntax.ast import Junk
from fluent.runtime.types import fluent_number
from fluent.runtime import FluentBundle, FluentResource

PACKAGE = Path(__file__).resolve().parents[1]


def catalogue(code):
    path = PACKAGE / "locales" / f"skill-finder.{code}.ftl"
    if (
        not path.is_file()
        and code == "en"
        and (PACKAGE.parents[1] / "skill-finder-specification").is_dir()
    ):
        path = PACKAGE.parents[1] / "src/skill-finder/locales" / path.name
    files = sorted(
        set((PACKAGE / "locales").glob(f"*.{code}.ftl"))
        | ({path} if path.is_file() else set())
    )
    if not files:
        return None
    bundle = FluentBundle([code], use_isolating=False)
    for source in files:
        try:
            resource = FluentResource(source.read_text(encoding="utf8"))
        except (OSError, UnicodeError):
            return None
        if not resource.body or any(isinstance(item, Junk) for item in resource.body):
            return None
        bundle.add_resource(resource, allow_overrides=True)
    return bundle


english = catalogue("en")
selected = None


def tr(identifier, **values):
    """Fallback individually for translations missing messages or variables."""
    for bundle in (selected, english):
        if bundle and bundle.has_message(identifier):
            result, errors = bundle.format_pattern(
                bundle.get_message(identifier).value,
                {
                    k: fluent_number(v, useGrouping=False) if type(v) is int else str(v)
                    for k, v in values.items()
                },
            )
            if not errors:
                return result
    return identifier


def system_language():
    """Use the Windows user default, never shell locale environment variables."""
    if os.name == "nt":
        import ctypes

        code = ctypes.create_unicode_buffer(85)
        if ctypes.windll.kernel32.GetUserDefaultLocaleName(code, len(code)):
            return code.value
    return "en"


def language(code="", command=""):
    global selected
    auto = code.lower() in ("", "auto", "c", "posix")
    if auto:
        code = system_language()
    short = re.split("[-_.]", code.lower())[0]
    selected = (
        english
        if short == "en"
        else catalogue(short) if re.fullmatch("[a-z]{2,3}", short) else None
    )
    if not selected and not auto and command != "search":
        print(tr("main-language-unsupported", language=code), file=sys.stderr)


language()
