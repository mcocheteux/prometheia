#!/usr/bin/env python3
"""Check keyboard focus through workspace and dialog updates in Chromium."""

import argparse
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright, expect

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "benchmark"))
from library_typing import serve
from make_desktop_fixture import pdf

PDF = pdf(0)
PDF_REPLY = list(len(PDF).to_bytes(8, "little") + bytes(4) + PDF)
APPENDIX = pdf(1, ("0.03 0.74 0.28",), text_y=55)
APPENDIX_REPLY = list(len(APPENDIX).to_bytes(8, "little") + bytes(4) + APPENDIX)

FIXTURE = """
(() => {
  const title = 'Calibration study';
  const base = {
    id: 'ref', title, kind: 'journalArticle', authors: 0, creators: 0, fields: {date:'2026', abstractNote: 0, title: null},
    attachments: [
      {id:'pdf', title:'Calibration PDF', filename:'calibration.pdf', available:true},
      {id:'appendix', title:'Method appendix', filename:'appendix.pdf', available:true},
    ], collections: ['calibration'], starred: false,
    annotations: [{id:'highlight', attachment:'pdf', kind:1, text:'Original highlight', comment:'',
      color:'#ffcc66', pageLabel:'1', sortIndex:'00000000', position:{pageIndex:0,rects:[[50,700,140,720]]}}],
    notes: [],
  };
  let reference = base;
  let latestAgentNote = null;
  const removedNotes = new Map();
  const removedHighlights = new Map();
  let delayStar = false;
  let delaySnapshot = false;
  window.snapshotCalls = 0;
  window.pdfLoads = [];
  window.delayStar = () => { delayStar = true; };
  window.delaySnapshot = () => { delaySnapshot = true; };
  window.refreshWithAgentNote = () => {
    latestAgentNote = (latestAgentNote || 'agent:note') + '-next';
    window.dispatchEvent(new Event('focus'));
  };
  window.__TAURI_INTERNALS__ = {
    transformCallback: () => 1,
    invoke: async (name, args) => {
      if (name === 'library_snapshot') {
        window.snapshotCalls++;
        const snapshot = {
          references: [structuredClone(reference)], collections: [{id:'calibration',name:'Calibration',library:'Fixture'}], latestAgentNote,
          fieldValues: ['Independent validation of the optical protocol.'], authorLists: [['Ada Lovelace']],
          creatorLists: [[{given:'Ada', family:'Lovelace', role:'author', literal:false}]], noteBodiesDeferred: true
        };
        if (delaySnapshot) {
          delaySnapshot = false;
          await new Promise(resolve => { window.finishSnapshot = resolve; });
        }
        return snapshot;
      }
      if (name === 'research_action') {
        if (args.action.type === 'searchPdfPage') return {hits: [], hasMore: false};
        if (args.action.type === 'pdfIndexStatus') return {indexed: 0, available: 1, pending: 1};
        if (args.action.type === 'pendingIndex') return [];
        return {inbox: [], merged: {}, searches: [], projects: []};
      }
      if (name === 'sync_status') return {target: {kind:'folder', path:'/tmp/sync-fixture'}, automatic: false};
      if (name === 'sync_now') return new Promise(resolve => {
        window.finishSync = () => resolve({updatedLibrary: false});
      });
      if (name === 'take_startup_intent') {
        const intent = localStorage.getItem('fixture.reader.intent');
        localStorage.removeItem('fixture.reader.intent');
        return JSON.parse(intent || 'null');
      }
      if (name === 'open_reader_pdf' && args.preview) return args.attachment === 'appendix' ? APPENDIX_REPLY : PDF_REPLY;
      if (name === 'open_reader_pdf') return new Promise(resolve => {
        window.pdfLoads.push(args.attachment);
        window.finishPdf = () => resolve(args.attachment === 'appendix' ? APPENDIX_REPLY : PDF_REPLY);
      });
      if (name === 'latest_agent_note') return latestAgentNote;
      if (name === 'reference_note_bodies') return structuredClone(reference.notes);
      if (name === 'reference_reading_items') return [{
        id: reference.id, notes: reference.notes.map(({id,title,attachment}) => ({id,title,attachment})),
        annotations: structuredClone(reference.annotations),
      }];
      if (name === 'write_reader_note') {
        reference.notes = [{id:'note', title:args.title, plainText:args.text, attachment:'pdf'}];
        return null;
      }
      if (name === 'remove_reader_note') {
        removedNotes.set(args.id, reference.notes.find(note => note.id === args.id));
        reference.notes = reference.notes.filter(note => note.id !== args.id);
        return null;
      }
      if (name === 'restore_reader_note') {
        reference.notes.push(removedNotes.get(args.id));
        removedNotes.delete(args.id);
        return null;
      }
      if (name === 'change_highlight') {
        reference.annotations = reference.annotations.map(row => row.id === args.id ? {...row, ...args.content} : row);
        return null;
      }
      if (name === 'remove_highlight') {
        removedHighlights.set(args.id, reference.annotations.find(row => row.id === args.id));
        reference.annotations = reference.annotations.filter(row => row.id !== args.id);
        return null;
      }
      if (name === 'restore_highlight') {
        reference.annotations.push(removedHighlights.get(args.id));
        removedHighlights.delete(args.id);
        return null;
      }
      if (name === 'agent_setup') return {
        platform:'linux', command:'/usr/bin/prometheia', arguments:['mcp','--library','/tmp/library'],
        access: {enabled: true, configured: true, collectionIds:['calibration']}
      };
      if (name === 'set_star') {
        if (delayStar) {
          delayStar = false;
          await new Promise(resolve => { window.finishStar = resolve; });
        }
        reference = {...reference, starred: args.starred};
        return { keeper: args.id, updatedReferenceIds: [args.id] };
      }
      return null;
    },
  };
})();
""".replace("APPENDIX_REPLY", str(APPENDIX_REPLY)).replace("PDF_REPLY", str(PDF_REPLY))

READING_POINT = """() => {
    const stage = document.querySelector('.reader-stage');
    return {
        x: stage.scrollLeft / (stage.scrollWidth - stage.clientWidth),
        y: stage.scrollTop / (stage.scrollHeight - stage.clientHeight),
    };
}"""

PASSAGE_IN_VIEW = """selector => {
    const mark = document.querySelector(selector);
    if (!mark) return false;
    const stage = document.querySelector('.reader-stage');
    const stageBox = stage.getBoundingClientRect();
    const toolbar = stage.previousElementSibling.getBoundingClientRect();
    const rect = mark.getBoundingClientRect();
    const left = stageBox.left + stage.clientLeft;
    const top = Math.max(stageBox.top, toolbar.bottom);
    const bottom = Math.min(stageBox.top + stage.clientHeight, innerHeight);
    return rect.top >= top - 1 && rect.bottom <= bottom + 1 &&
        rect.left >= left - 1 && rect.right <= left + stage.clientWidth + 1;
}"""


MARK_BOX = """selector => {
    const pdf = document.querySelector('.pdf-page[data-active-page]').getBoundingClientRect();
    const mark = document.querySelector(selector).getBoundingClientRect();
    return [(mark.left - pdf.left) / pdf.width, (mark.top - pdf.top) / pdf.height,
            (mark.right - pdf.left) / pdf.width, (mark.bottom - pdf.top) / pdf.height];
}"""


def check_continuous_reader(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 780})
    document = pdf(0, tuple("0.12 0.32 0.74" for _ in range(119)))
    # Use a landscape page in the middle; the equal-length replacement retains valid PDF offsets.
    portrait = b"/MediaBox [0 0 612 792]"
    boxes = document.split(portrait)
    document = boxes[0] + b"".join(
        (b"/MediaBox [0 0 792 612]" if number == 70 else portrait) + part
        for number, part in enumerate(boxes[1:], 1)
    )
    reply = list(len(document).to_bytes(8, "little") + bytes(4) + document)
    page.add_init_script(FIXTURE.replace(str(PDF_REPLY), str(reply)))
    page.goto(url)
    page.locator(".paper-row.selected").press("Control+Enter")
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    stage = page.get_by_role("main", name="PDF reading area")
    active = page.locator('.pdf-page[data-active-page][data-painted="true"]')
    expect(active).to_have_attribute("data-page", "1")
    expect(page.locator(".pdf-page")).to_have_count(120)
    stage_handle = stage.element_handle()
    first_canvas = page.locator('.pdf-page[data-page="1"] canvas').element_handle()
    page.wait_for_function("""document.querySelector('.pdf-page[data-page="2"][data-painted=true]')""")
    stage.evaluate("""stage => stage.scrollTop = stage.querySelector('[data-page="2"]').offsetTop""")
    expect(active).to_have_attribute("data-page", "2")
    assert stage_handle.evaluate("stage => stage.isConnected")
    assert first_canvas.evaluate("canvas => canvas.isConnected")
    assert page.locator(".pdf-page canvas").count() <= 12
    stage.evaluate("""stage => stage.scrollTop = stage.querySelector('[data-page="70"]').offsetTop""")
    expect(active).to_have_attribute("data-page", "70")
    assert active.evaluate("page => page.offsetWidth > page.offsetHeight")
    assert page.locator(".pdf-page canvas").count() <= 12
    assert not first_canvas.evaluate("canvas => canvas.isConnected")
    status = page.locator(".reader-page-status")
    expect(status).to_have_text("Page 70 of 120")
    status.click()
    field = page.get_by_role("spinbutton", name="PDF page number")
    field.fill("105")
    field.press("Enter")
    expect(active).to_have_attribute("data-page", "105")
    expect(status).to_have_text("Page 105 of 120")
    assert stage_handle.evaluate("stage => stage.isConnected")
    stage.press("Home")
    expect(active).to_have_attribute("data-page", "1")
    stage.press("End")
    expect(active).to_have_attribute("data-page", "120")
    assert page.locator(".pdf-page canvas").count() <= 12
    page.close()


def check_contents(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 720})
    bookmarked = pdf(0, ("0.03 0.74 0.28",), contents=True)
    reply = list(len(bookmarked).to_bytes(8, "little") + bytes(4) + bookmarked)
    page.add_init_script(FIXTURE.replace(str(PDF_REPLY), str(reply)))
    page.goto(url)
    page.locator(".paper-row.selected").press("Control+Enter")
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    rendered = page.locator('.pdf-page[data-active-page][data-painted="true"]')
    expect(rendered).to_have_attribute("data-page", "1")
    canvas = rendered.locator("canvas").element_handle()
    toggle = page.get_by_role("button", name="PDF contents", exact=True)
    contents = page.get_by_role("navigation", name="PDF contents")
    expect(contents).to_be_hidden()
    toggle.press("Enter")
    expect(contents.get_by_role("heading", name="Contents")).to_be_focused()
    expect(contents.get_by_role("button", name="Introduction")).to_be_visible()
    expect(contents.get_by_text("External appendix")).to_have_count(0)
    assert canvas.evaluate("el => el === document.querySelector('.pdf-page[data-active-page] canvas')")

    branch = contents.get_by_role("button", name="Subsections of Methods & calibration")
    branch.press("Enter")
    expect(branch).to_have_attribute("aria-expanded", "true")
    expect(branch).to_be_focused()
    expect(contents.get_by_role("button", name="Footer procedure")).to_be_visible()
    contents.get_by_role("button", name="Missing target").press("Enter")
    expect(contents.get_by_role("status")).to_have_text("This section could not be opened.")
    expect(rendered).to_have_attribute("data-page", "1")
    page.keyboard.press("Escape")
    expect(toggle).to_be_focused()
    expect(contents).to_be_hidden()

    toggle.press("Enter")
    contents.get_by_role("button", name="Methods & calibration", exact=True).press("Enter")
    expect(rendered).to_have_attribute("data-page", "2")
    expect(toggle).to_be_focused()
    expect(contents).to_be_hidden()
    toggle.press("Enter")
    contents.get_by_role("button", name="Footer procedure").press("Enter")
    expect(rendered).to_have_attribute("data-page", "2")
    expect(toggle).to_be_focused()
    page.wait_for_function("""() =>
        Math.max(scrollY, document.querySelector('.reader-stage').scrollTop) > 25
    """)
    page.get_by_role("main", name="PDF reading area").press("ArrowLeft")
    expect(rendered).to_have_attribute("data-page", "1")
    page.get_by_role("link", name="Jump to footer procedure").press("Enter")
    expect(rendered).to_have_attribute("data-page", "2")
    expect(page.get_by_role("main", name="PDF reading area")).to_be_focused()

    page.get_by_role("button", name="Library", exact=True).click()
    details = page.get_by_role("complementary", name="Reference details")
    if not details.is_visible():
        page.locator(".paper-row[data-active-row]").click()
    page.get_by_role("button", name="Method appendix", exact=True).click()
    page.wait_for_function("window.pdfLoads.length === 2")
    page.evaluate("window.finishPdf()")
    expect(rendered).to_have_attribute("data-document", "appendix")
    toggle.press("Enter")
    expect(contents.get_by_role("status")).to_have_text("This PDF has no table of contents.")
    page.close()


def check_doi_discovery(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 720}, locale="en-US")
    page.add_init_script(FIXTURE + """
      (() => {
        const invoke = window.__TAURI_INTERNALS__.invoke;
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          if (name === 'search_reference_dois') return new Promise(resolve => {
            window.sentSearch = args;
            window.finishDoiSearch = () => resolve([
              {title:'Calibration study', firstAuthorFamily:'Curie', year:'2026', doi:'10.1234/other'},
              {title:'Calibration study', firstAuthorFamily:'Lovelace', authors:'Ada Lovelace',
                journal:'Test Journal', year:'2026', doi:'10.1234/match'},
            ]);
          });
          if (name === 'lookup_doi') return {fields:{title:'Crossref title', year:'2025',
            journal:'Test Journal', volume:'7'}, creators:[]};
          if (name === 'update_reference') { window.savedEdit = args; return null; }
          return invoke(name, args);
        };
      })();
    """)
    page.goto(url)
    if width <= 940:
        page.locator(".paper-row[data-active-row]").click()
    page.locator(".paper-actions summary").click()
    page.get_by_role("button", name="Edit", exact=True).filter(visible=True).click()
    dialog = page.get_by_role("dialog", name="Edit reference")
    title = dialog.get_by_role("textbox", name="Title", exact=True)
    search = dialog.get_by_role("button", name="Find DOI")
    doi = dialog.get_by_role("textbox", name="DOI", exact=True)
    matches = dialog.get_by_role("list", name="Crossref matches")
    save = dialog.get_by_role("button", name="Save changes")

    search.press("Enter")
    expect(save).to_be_disabled()
    assert page.evaluate("window.sentSearch") == {"title": "Calibration study"}
    title.fill("Changed title")
    page.evaluate("window.finishDoiSearch()")
    expect(dialog.get_by_role("status")).to_have_text("Search again with the updated details.")
    expect(matches).to_be_hidden()

    title.fill("Calibration study")
    search.press("Enter")
    page.evaluate("window.finishDoiSearch()")
    best = matches.get_by_role("button").first
    expect(best).to_contain_text("Ada Lovelace · Test Journal · 2026")
    expect(best).to_be_focused()
    best.press("Enter")
    expect(doi).to_have_value("10.1234/match")
    expect(doi).to_be_focused()
    expect(matches).to_be_hidden()
    assert page.evaluate("window.savedEdit === undefined")

    dialog.get_by_role("button", name="Fill missing fields").click()
    expect(dialog.get_by_role("status")).to_contain_text("2 fields filled from Crossref")
    expect(title).to_have_value("Calibration study")
    expect(dialog.get_by_role("textbox", name="Publication date")).to_have_value("2026")
    save.click()
    expect(dialog).to_be_hidden()
    assert page.evaluate("window.savedEdit.fields.fields") == {"DOI": "10.1234/match"}
    assert page.evaluate("window.savedEdit.fields.enrichment.fields") == {
        "publicationTitle": "Test Journal", "volume": "7"
    }
    page.close()


def check_citation_refresh(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 900}, locale="en-US")
    fixture = FIXTURE.replace("fields: {date:'2026',", "fields: {date:'2026', DOI:'10.1234/calibration',")
    fixture = fixture.replace(
        "      if (name === 'latest_agent_note')",
        '''
      if (name === 'citation_metrics') {
        const saved = {
          citationCount: 0, referenceCount: 4, checkedAt: Math.floor(Date.now() / 1000) - 8 * 86400,
          notices: [{kind:'retraction', date:'2024-07-26', source:'retraction-watch'}],
        };
        if (!args.refresh) return saved;
        window.citationRequests = (window.citationRequests || 0) + 1;
        return new Promise((resolve, reject) => {
          window.finishCitationRefresh = successful => {
            if (successful) resolve({...saved, citationCount: 7, referenceCount: null, source: 'OpenAlex', notices: []});
            else reject('Crossref is unavailable.');
          };
        });
      }
      if (name === 'latest_agent_note')''',
    )
    page.add_init_script(fixture)
    page.goto(url)
    count = page.locator("[data-citation-result]")
    status = page.locator("[data-citation-status]")
    retraction = page.locator("[data-publication-notices]").get_by_text("Retraction", exact=True)
    refresh = page.get_by_role("button", name="Refresh", exact=True)
    expect(count).to_have_text("No citations indexed")
    expect(retraction).to_be_visible()

    inspector = page.get_by_role("complementary", name="Reference details")
    expect(inspector.get_by_role("switch")).to_have_count(0)
    expect(inspector.locator(".inspector-label img")).to_have_count(0)
    settings = page.get_by_role("button", name="Settings", exact=True)
    automatic = page.get_by_role("dialog", name="Settings").get_by_role("switch", name="Automatic citation counts")
    settings.press("Enter")
    expect(automatic).not_to_be_checked()
    automatic.check()
    page.keyboard.press("Escape")
    expect(settings).to_be_focused()
    page.wait_for_function("window.citationRequests === 1")
    page.locator(".paper-row.selected").click()
    expect(status).to_have_text("Checking citation counts…")
    expect(count).to_have_text("No citations indexed")
    expect(retraction).to_be_visible()

    page.evaluate("window.finishCitationRefresh(false)")
    expect(status).to_have_text("Crossref is unavailable.")
    expect(count).to_have_text("No citations indexed")
    expect(retraction).to_be_visible()
    expect(refresh).to_be_enabled()

    settings.press("Enter")
    expect(automatic).to_be_checked()
    automatic.uncheck()
    page.keyboard.press("Escape")
    refresh.click()
    page.wait_for_function("window.citationRequests === 2")
    page.locator(".paper-row.selected").click()
    expect(count).to_have_text("No citations indexed")
    page.evaluate("window.finishCitationRefresh(true)")
    expect(count).to_have_text("7 citations")
    expect(page.locator("[data-citation-source]")).to_contain_text("OpenAlex")
    expect(retraction).to_have_count(0)
    expect(status).to_have_text("")
    page.close()


def check_linked_pdf_mapping(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 700}, locale="en-US")
    page.add_init_script(FIXTURE + r"""
      (() => {
        const invoke = window.__TAURI_INTERNALS__.invoke;
        const oldFolder = 'C:\\Research\\Previous folder';
        const unresolved = {id:'moved', title:'Calibration study', filename:'paper.pdf',
          linkedPath:oldFolder + '\\nested\\paper.pdf', reason:'Outside the selected linked PDF folder'};
        const report = {references:1, collections:1, notes:1, highlights:1, otherAnnotations:0,
          existingReferences:1, pdfs:0, restoredPdfs:0, missingPdfs:[unresolved]};
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          if (name === 'plugin:dialog|open') return args.options.directory ? '/tmp/current' : '/tmp/zotero.sqlite';
          if (name === 'preview_zotero') {
            window.previewArgs = args;
            if (args.previousLinkedBase === 'Previous folder') throw 'Enter the full path of the original linked PDF folder.';
            return args.previousLinkedBase === oldFolder ? {...report, pdfs:1, restoredPdfs:1, missingPdfs:[]} : report;
          }
          if (name === 'import_zotero') {
            window.importArgs = args;
            return {...report, pdfs:1, restoredPdfs:1, missingPdfs:[]};
          }
          return invoke(name, args);
        };
      })();
    """)
    page.goto(url)
    page.get_by_role("button", name="Import", exact=True).click()
    page.get_by_role("dialog", name="Import references").get_by_role("button", name="Zotero library").click()
    dialog = page.get_by_role("dialog", name="Import from Zotero")
    dialog.get_by_role("button", name="Choose database").click()
    expect(dialog.get_by_text("1 PDF is missing")).to_be_visible()
    dialog.get_by_role("button", name="Choose linked PDF folder").click()
    dialog.get_by_text("Linked PDFs moved to a new folder", exact=True).click()
    original = dialog.get_by_role("textbox", name="Original folder path")
    expect(original).to_be_visible()

    confirm = dialog.get_by_role("button", name="Reimport library")
    original.fill("Previous folder")
    expect(confirm).to_be_disabled()
    original.press("Enter")
    expect(dialog.get_by_role("alert")).to_have_text("Enter the full path of the original linked PDF folder.")
    expect(original).to_be_focused()

    old_folder = r"C:\Research\Previous folder"
    original.fill(old_folder)
    original.press("Enter")
    expect(dialog.get_by_text("1 PDF ready to restore", exact=False)).to_be_visible()
    expect(dialog.get_by_role("region", name="Zotero import preview")).to_be_focused()
    expect(dialog.get_by_text("1 PDF is missing")).to_be_hidden()
    assert page.evaluate("window.previewArgs") == {
        "source": "/tmp/zotero.sqlite", "linkedBase": "/tmp/current", "locations": {},
        "previousLinkedBase": old_folder,
    }
    assert confirm.bounding_box()["y"] + confirm.bounding_box()["height"] <= 700

    original.fill("")
    original.press("Enter")
    expect(dialog.get_by_text("1 PDF is missing")).to_be_visible()
    assert page.evaluate("window.previewArgs.previousLinkedBase") is None
    dialog.get_by_text("Linked PDFs moved to a new folder", exact=True).click()
    original.fill(old_folder)
    original.press("Enter")
    expect(dialog.get_by_text("1 PDF ready to restore", exact=False)).to_be_visible()
    confirm.click()
    expect(page.get_by_role("dialog", name="Zotero import complete")).to_be_visible()
    assert page.evaluate("window.importArgs") == page.evaluate("window.previewArgs")
    page.close()


def check_appearance(browser, url):
    page = browser.new_page(viewport={"width": 1200, "height": 780}, color_scheme="dark")
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = (name, args) => {
        if (name === 'plugin:app|set_app_theme') window.nativeTheme = args.theme;
        return invoke(name, args);
      };
    """)
    page.goto(url)
    html = page.locator("html")
    expect(html).to_have_attribute("data-theme", "dark")
    page.get_by_role("button", name="Settings", exact=True).click()
    appearance = page.get_by_role("combobox", name="Appearance")
    expect(appearance).to_have_value("system")
    appearance.focus()
    appearance.select_option("light")
    expect(html).to_have_attribute("data-theme", "light")
    expect(appearance).to_be_focused()
    assert page.evaluate("window.nativeTheme") == "light"
    appearance.select_option("dark")
    page.emulate_media(color_scheme="light")
    expect(html).to_have_attribute("data-theme", "dark")

    page.reload()
    expect(html).to_have_attribute("data-theme", "dark")
    assert page.evaluate("window.nativeTheme") == "dark"
    page.get_by_role("button", name="Read paper").click()
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_css("background-color", "rgb(255, 255, 255)")
    expect(page.locator(".reader-stage")).to_have_css("color-scheme", "dark")
    page.get_by_role("button", name="Library", exact=True).click()
    page.get_by_role("button", name="Settings", exact=True).click()
    expect(appearance).to_have_value("dark")
    appearance.select_option("system")
    expect(html).to_have_attribute("data-theme", "light")
    assert page.evaluate("window.nativeTheme") is None
    page.emulate_media(color_scheme="dark")
    expect(html).to_have_attribute("data-theme", "dark")
    appearance.select_option("sepia")
    expect(html).to_have_attribute("data-theme", "sepia")
    expect(html).to_have_css("background-color", "rgb(247, 239, 223)")
    assert page.evaluate("window.nativeTheme") == "light"
    page.reload()
    expect(html).to_have_attribute("data-theme", "sepia")
    page.get_by_role("button", name="Settings", exact=True).click()
    expect(appearance).to_have_value("sepia")
    page.close()


def check_project_management(browser, url):
    page = browser.new_page(viewport={"width": 960, "height": 720})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = (name, args) => {
        if (name !== 'research_action') return invoke(name, args);
        const projects = JSON.parse(localStorage.getItem('fixture-projects') || '[]');
        const action = args.action;
        if (action.type === 'load') return {inbox: [], merged: {}, searches: [], projects};
        if (action.type === 'project') return {clips: [], evidence: []};
        if (action.type === 'newProject') projects.push({id: 1, name: action.name});
        if (action.type === 'renameProject') projects.find(row => row.id === action.project).name = action.name;
        if (action.type === 'setProjectFolder') projects.find(row => row.id === action.project).folder = action.folder;
        if (action.type === 'deleteProject') projects.splice(projects.findIndex(row => row.id === action.project), 1);
        localStorage.setItem('fixture-projects', JSON.stringify(projects));
        if (action.type === 'newProject') return 1;
      };
    """)
    page.goto(url)
    page.get_by_role("button", name="Projects", exact=True).click()
    add = page.get_by_role("button", name="New project")
    dialog = page.get_by_role("dialog")
    add.click()
    name = dialog.get_by_role("textbox", name="Project name")
    expect(name).to_be_focused()
    name.fill("Protocol review")
    dialog.get_by_role("button", name="Create project").click()
    projects = page.get_by_role("combobox", name="Project", exact=True)
    expect(projects.locator("option")).to_have_text("Protocol review")
    page.get_by_role("button", name="Rename project").click()
    expect(name).to_have_value("Protocol review")
    name.fill("Evidence <Review>")
    dialog.get_by_role("button", name="Save name").click()
    expect(projects.locator("option")).to_have_text("Evidence <Review>")
    page.get_by_role("button", name="Link a folder").click()
    dialog.get_by_label("Folder").select_option("calibration")
    dialog.get_by_role("button", name="Save source folder").click()
    expect(page.get_by_role("heading", name="Sources 1")).to_be_visible()
    expect(page.get_by_role("button", name="Calibration study", exact=True)).to_be_visible()
    page.get_by_role("button", name="Link BibTeX", exact=True).click()
    expect(dialog.get_by_label("Include in the new file")).to_have_value("calibration")
    page.keyboard.press("Escape")
    delete = page.get_by_role("button", name="Delete project")
    delete.click()
    cancel = dialog.get_by_role("button", name="Cancel", exact=True)
    expect(cancel).to_be_focused()
    cancel.click()
    expect(projects.locator("option")).to_have_text("Evidence <Review>")
    delete.click()
    dialog.get_by_role("button", name="Delete project").click()
    expect(projects).to_have_count(0)
    expect(add).to_be_focused()
    page.close()


def check_group_map(browser, url, width, height):
    page = browser.new_page(viewport={"width": width, "height": height})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = (name, args) => {
        if (name === 'research_groups') return args.kind === 'author'
          ? [{key: 'ada', label: 'Ada Lovelace', paper_count: 2}]
          : [{key: 'optics', label: 'Optical calibration', paper_count: 3},
             {key: 'sensors', label: 'Sensor accuracy', paper_count: 2}];
        if (name === 'research_group_papers') return ['ref'];
        return invoke(name, args);
      };
    """)
    page.goto(url)
    page.locator(".reference-tools > summary").click()
    page.get_by_role("button", name="Explore groups").click()
    expect(page.get_by_role("heading", name="Map")).to_be_visible()
    graph = page.get_by_role("region", name="Research group map")
    expect(graph).to_be_visible()
    node = graph.get_by_role("button", name="Optical calibration", exact=True)
    node.click()
    expect(node).to_have_attribute("aria-pressed", "true")
    expect(page.get_by_role("region", name="Selected group")).to_contain_text("3 papers")
    page.get_by_role("button", name="Zoom in map").click()
    assert graph.evaluate("(element) => element.scrollWidth > element.clientWidth")
    page.get_by_role("button", name="List", exact=True).click()
    expect(page.get_by_role("list", name="Research groups")).to_contain_text("Sensor accuracy")
    page.get_by_role("button", name="Authors", exact=True).click()
    page.get_by_role("button", name="Graph", exact=True).click()
    graph.get_by_role("button", name="Ada Lovelace", exact=True).click()
    page.get_by_role("button", name="View papers").click()
    expect(page.get_by_role("heading", name="Ada Lovelace", exact=True)).to_be_visible()
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    page.close()





def check_agent_pdf_refresh(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 800})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      let revision = null;
      window.completeAgentPdf = () => {
        revision = 'pdf-change';
        window.dispatchEvent(new Event('focus'));
      };
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'latest_agent_pdf_download') return revision;
        const result = await invoke(name, args);
        if (name === 'library_snapshot') {
          result.latestAgentPdfDownload = revision;
          result.references[0].fields.DOI = '10.48550/arxiv.2305.18290';
          if (!revision) result.references[0].attachments = [];
        }
        return result;
      };
    """)
    page.goto(url)
    expect(page.get_by_role("button", name="Download arXiv PDF")).to_be_visible()
    page.evaluate("window.completeAgentPdf()")
    expect(page.get_by_role("button", name="Read paper")).to_be_visible()
    expect(page.get_by_role("button", name="Download arXiv PDF")).to_have_count(0)
    page.close()


def check_agent_project_proposal(browser, url):
    page = browser.new_page(viewport={"width": 1240, "height": 720})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      const proposal = {id:'calibration-review', targetFolder:null, draft:{
        name:'Calibration studies', folderOnly:false, paperIds:['ref'], searches:[
          {name:'Optics',query:'optical protocol',matchMode:'phrase'}
        ], evidence:[{attachment:'pdf',page:1,quote:'Optical calibration under controlled motion.',
          method:'Experiment',sample:'Seven systems',finding:'Draft finding',limitation:''}]
      }};
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'set_agent_access') {
          window.savedAgentAccess = args;
          return null;
        }
        if (name === 'research_action') {
          switch (args.action.type) {
            case 'load': return {inbox:[], merged:{}, searches:[], proposalCount:window.appliedProposal ? 0 : 1,
              projects: window.appliedProposal ? [{id:1,name:window.appliedProposal.review.name,folder:'calibration'}] : []};
            case 'agentProposals': return window.appliedProposal ? [] : [proposal];
            case 'applyAgentProposal':
              window.appliedProposal = args.action;
              return {projectId:1, collectionId:'calibration'};
            case 'project':
              return {clips:[], evidence:window.appliedProposal.review.evidence.map((row,index) =>
                [index,{...row,attachment:'pdf',page:1}])};
          }
        }
        return invoke(name,args);
      };
    """)
    page.goto(url)
    page.get_by_role("button", name="Settings", exact=True).click()
    dialog = page.get_by_role("dialog")
    dialog.get_by_role("button", name="Agent access").click()
    proposals = dialog.get_by_role("switch", name="Allow project proposals")
    expect(proposals).not_to_be_checked()
    proposals.check()
    downloads = dialog.get_by_role("switch", name="Allow arXiv PDF downloads")
    expect(downloads).not_to_be_checked()
    downloads.check()
    dialog.get_by_role("button", name="Save access").click()
    page.wait_for_function("window.savedAgentAccess?.allowProjectProposals && window.savedAgentAccess?.allowPdfDownloads")
    page.keyboard.press("Escape")
    page.get_by_role("button", name="Projects", exact=True).click()
    page.get_by_role("button", name="Agent proposals (1)").click()
    dialog.get_by_role("button", name="Review", exact=True).click()
    dialog.get_by_label("Finding").fill("Revised finding")
    dialog.locator('[name="paper"]').uncheck()
    dialog.get_by_role("button", name="Page 1", exact=False).click()
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    expect(page.locator(".pdf-page[data-active-page][data-painted=true]")).to_be_visible()
    page.get_by_role("button", name="Back to proposal").click()
    expect(dialog.get_by_label("Finding")).to_have_value("Revised finding")
    expect(dialog.locator('[name="paper"]')).not_to_be_checked()
    dialog.get_by_role("button", name="Apply selected changes").click()
    expect(page.get_by_role("cell", name="Revised finding", exact=True)).to_be_visible()
    action = page.evaluate("window.appliedProposal")
    assert action["id"] == "calibration-review"
    assert action["review"]["paperIds"] == []
    assert action["review"]["searches"] == [0]
    assert action["review"]["evidence"][0]["finding"] == "Revised finding"
    page.close()


def check_unified_library_search(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 780})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      let inbox = ['ref'];
      window.pdfQueries = [];
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'research_action') {
          const action = args.action;
          if (action.type === 'load') return {inbox, merged:{}, searches:[], projects:[]};
          if (action.type === 'inboxDone') { inbox = []; return null; }
          if (action.type === 'searchPdfPage') {
            window.pdfQueries.push(action);
            return { hits: action.query === 'fixture' ? [{ attachment:'appendix', page:2,
              title:'Calibration study', excerpt:'Prometheia benchmark fixture', paperPosition:1 }] : [], hasMore:false };
          }
        }
        return invoke(name,args);
      };
    """)
    page.goto(url)
    sidebar = page.get_by_role("complementary", name="Library navigation")
    if width > 940:
        workspace = sidebar.get_by_role("navigation", name="Workspace")
        expect(workspace.get_by_role("button", name="Inbox", exact=True).locator('.inbox-badge')).to_have_text("1")
        expect(workspace.get_by_role("button", name="Search PDFs", exact=True)).to_have_count(0)
        expect(workspace.get_by_role("button", name="Map", exact=True)).to_be_visible()
        expect(workspace.get_by_role("button", name="Statistics", exact=True)).to_be_visible()
    else:
        expect(sidebar.get_by_role("combobox", name="Library views").locator('option[value="inbox"]')).to_have_text("Inbox (1)")
    query = page.locator('#desktop-query')
    query.fill('fixture')
    preview = page.get_by_role("region", name="PDF text results")
    expect(preview.get_by_text('1 matching page', exact=True)).to_be_visible()
    expect(preview.get_by_role('button', name='Calibration study Open page 2 Prometheia benchmark fixture')).to_be_visible()
    assert page.evaluate('window.pdfQueries.at(-1).collection === null')
    expect(page.locator('.paper-row')).to_have_count(0)
    preview.get_by_role('button', name='View all pages').click()
    expect(query).to_have_value('fixture')
    expect(page.locator('[data-desktop="open-pdf-hit"]')).to_have_count(1)
    page.get_by_role('button', name='All results', exact=True).click()
    expect(preview.get_by_text('1 matching page', exact=True)).to_be_visible()
    expect(query).to_have_value('fixture')
    if width > 940:
        sidebar.get_by_role('button', name='Calibration', exact=True).click()
    else:
        sidebar.get_by_role('combobox', name='Library views').select_option('calibration')
    query.fill('fixture')
    expect(preview.get_by_text('1 matching page', exact=True)).to_be_visible()
    assert page.evaluate('window.pdfQueries.at(-1).collection === "calibration"')
    preview.locator('[data-desktop="open-pdf-hit"]').click()
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate('window.finishPdf()')
    expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute('data-page','2')
    page.get_by_role('button', name='Back to search').click()
    expect(query).to_have_value('fixture')
    expect(preview.get_by_text('1 matching page', exact=True)).to_be_visible()
    query.fill('')
    expect(preview).to_have_count(0)
    if width > 940:
        sidebar.get_by_role('button', name='Inbox', exact=True).click()
    else:
        sidebar.get_by_role('combobox', name='Library views').select_option('inbox')
    page.get_by_role('button', name='Mark as reviewed').click()
    if width > 940:
        expect(sidebar.locator('.inbox-badge')).to_have_count(0)
    else:
        expect(sidebar.get_by_role('combobox', name='Library views').locator('option[value="inbox"]')).to_have_text('Inbox')
    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
    page.close()


def check_context_menus(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 800})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      let folderName = 'Calibration';
      window.contextCopies = [];
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'copy_research_content') { window.contextCopies.push(args.text); return null; }
        if (name === 'rename_collection') { folderName = args.name; return null; }
        const result = await invoke(name, args);
        if (name === 'library_snapshot') result.collections[0].name = folderName;
        return result;
      };
    """)
    page.goto(url)
    row = page.locator('.paper-row.selected')
    row.click(button='right')
    menu = page.get_by_role('menu', name='Paper actions')
    expect(menu).to_be_visible()
    expect(menu.get_by_role('menuitem', name='Read paper')).to_be_focused()
    page.keyboard.press('End')
    expect(menu.get_by_role('menuitem', name='Delete from library')).to_be_focused()
    page.keyboard.press('Enter')
    deletion = page.get_by_role('dialog', name='Delete from library')
    expect(deletion).to_be_visible()
    deletion.get_by_role('button', name='Cancel').click()
    expect(deletion).to_be_hidden()
    row.focus()
    expect(row).to_be_focused()
    row.press('Shift+F10')
    expect(menu).to_be_visible()
    page.keyboard.press('Escape')
    expect(menu).to_be_hidden()
    expect(row).to_be_focused()
    folder = page.get_by_role('complementary', name='Library navigation').get_by_role('button', name='Calibration', exact=True)
    folder.click(button='right')
    folder_menu = page.get_by_role('menu', name='Folder actions')
    expect(folder_menu.get_by_role('menuitem', name='Export references')).to_be_visible()
    folder_menu.get_by_role('menuitem', name='Rename folder').click()
    rename = page.get_by_role('dialog', name='Rename folder')
    expect(rename.get_by_label('Name')).to_have_value('Calibration')
    rename.get_by_label('Name').fill('Optics')
    rename.get_by_role('button', name='Rename folder').click()
    expect(page.get_by_role('heading', name='Optics')).to_be_visible()
    assert page.locator('#desktop-query').evaluate("el => el.dispatchEvent(new MouseEvent('contextmenu', {bubbles:true,cancelable:true}))")
    assert not page.locator('.workspace-content').evaluate("el => el.dispatchEvent(new MouseEvent('contextmenu', {bubbles:true,cancelable:true}))")
    row.click(button='right')
    menu.get_by_role('menuitem', name='Read paper').click()
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate('window.finishPdf()')
    text = page.locator('.pdf-text-layer span').filter(has_text='fixture').first
    expect(text).to_be_visible()
    text.evaluate("el => { const r = document.createRange(); r.selectNodeContents(el); const s = getSelection(); s.removeAllRanges(); s.addRange(r); }")
    text.click(button='right')
    pdf_menu = page.get_by_role('menu', name='PDF actions')
    expect(pdf_menu.get_by_role('menuitem', name='Copy with citation')).to_be_enabled()
    pdf_menu.get_by_role('menuitem', name='Copy with citation').click()
    page.wait_for_function('window.contextCopies.length === 1')
    assert 'prometheia://open?attachment=pdf&page=1' in page.evaluate('window.contextCopies[0]')
    assert 'fixture' in page.evaluate('window.contextCopies[0]')
    text.evaluate("el => { const r = document.createRange(); r.selectNodeContents(el); const s = getSelection(); s.removeAllRanges(); s.addRange(r); }")
    text.click(button='right')
    pdf_menu.get_by_role('menuitem', name='Highlight').click()
    highlight = page.get_by_role('dialog', name='Add highlight')
    assert 'fixture' in highlight.get_by_label('Selected text').input_value()
    page.keyboard.press('Escape')
    page.close()


def check_direct_selection(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 800})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.batchRequests = [];
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'file_references' || name === 'move_references_between_collections' || name === 'delete_references') {
          window.batchRequests.push({name, args});
          if (name === 'move_references_between_collections') return {changed:args.references.length};
          return args.references.length;
        }
        const result = await invoke(name,args);
        if (name === 'library_snapshot') {
          const base = result.references[0];
          base.fields.date = '2026';
          result.collections.push({id:'destination',name:'Destination',library:'Fixture'});
          for (const [id, title, year] of [['b','Second paper','2025'],['c','Third paper','2024'],['d','Fourth paper','2023']]) {
            result.references.push({...base,id,title,fields:{date:year},attachments:[],annotations:[]});
          }
        }
        return result;
      };
    """)
    page.goto(url)
    nav = page.get_by_role('complementary', name='Library navigation')
    nav.get_by_role('button', name='Calibration',exact=True).click()
    rows = page.locator('.paper-row')
    expect(rows).to_have_count(4)
    title_header = page.locator('[data-desktop=sort-column][data-value=Title]')
    year_header = page.locator('[data-desktop=sort-column][data-value=Year]')
    title_header.click()
    expect(rows.nth(1)).to_contain_text('Fourth paper')
    title_header.click()
    expect(rows.first).to_contain_text('Third paper')
    year_header.click()
    expect(rows.first).to_contain_text('Calibration study')
    expect(page.get_by_role('button',name='Select',exact=True)).to_have_count(0)
    expect(page.get_by_role('button',name='PDF text',exact=True)).to_have_count(0)
    def selected(ids):
        expect(page.locator('.paper-row[aria-pressed="true"]')).to_have_count(len(ids))
        assert set(page.locator('.paper-row[aria-pressed="true"]').evaluate_all('rows => rows.map(row=>row.dataset.value)')) == set(ids)
    rows.nth(0).click()
    rows.nth(2).click(modifiers=['Control'])
    selected(['ref','c'])
    expect(page.locator('#selection-count')).to_have_text('2 selected')
    expect(page.locator('.reference-selection')).to_have_count(0)
    expect(page.locator('[data-select-reference]')).to_have_count(0)
    rows.nth(2).click(modifiers=['Control'])
    selected(['ref'])
    rows.nth(0).click()
    rows.nth(2).click(modifiers=['Shift'])
    selected(['ref','b','c'])
    rows.nth(1).click(button='right')
    menu = page.get_by_role('menu',name='3 papers selected')
    expect(menu).to_be_visible()
    menu.get_by_role('menuitem',name='Move papers').click()
    filing = page.get_by_role('dialog',name='File from Calibration')
    expect(filing.get_by_label('Action')).to_have_value('move')
    filing.get_by_label('Destination').select_option('destination')
    expect(filing.get_by_role('button',name='Move papers')).to_be_enabled()
    filing.get_by_role('button',name='Cancel').click()
    selected(['ref','b','c'])
    rows.nth(1).click(button='right')
    menu.get_by_role('menuitem',name='File papers').click()
    expect(filing.get_by_label('Action')).to_have_value('add')
    filing.get_by_label('Destination').select_option('destination')
    filing.get_by_role('button',name='Add to folder').click()
    expect(filing).to_be_hidden()
    request=page.evaluate('window.batchRequests[0]')
    assert request['name']=='file_references'
    assert set(request['args']['references'])=={'ref','b','c'}
    rows.nth(0).click()
    rows.nth(2).click(modifiers=['Shift'])
    rows.nth(1).click(button='right')
    page.get_by_role('menu',name='3 papers selected').get_by_role('menuitem',name='Move papers').click()
    filing.get_by_label('Destination').select_option('destination')
    filing.get_by_role('button',name='Move papers').click()
    expect(filing).to_be_hidden()
    moved=page.evaluate('window.batchRequests[1]')
    assert moved['name']=='move_references_between_collections'
    assert set(moved['args']['references'])=={'ref','b','c'}
    assert moved['args']['source']=='calibration' and moved['args']['destination']=='destination'
    rows.nth(0).click()
    rows.nth(3).click(modifiers=['Shift'])
    selected(['ref','b','c','d'])
    rows.nth(0).click(button='right')
    menu=page.get_by_role('menu',name='4 papers selected')
    menu.get_by_role('menuitem',name='Delete from library').click()
    deletion = page.get_by_role('dialog',name='Delete from library')
    expect(deletion.get_by_text('Delete 4 references from',exact=False)).to_be_visible()
    deletion.get_by_role('button',name='Cancel').click()
    selected(['ref','b','c','d'])
    rows.nth(0).click(button='right')
    page.get_by_role('menu',name='4 papers selected').get_by_role('menuitem',name='Delete from library').click()
    deletion.get_by_role('button',name='Delete references').click()
    expect(deletion).to_be_hidden()
    deleted=page.evaluate('window.batchRequests[2]')
    assert deleted['name']=='delete_references' and set(deleted['args']['references'])=={'ref','b','c','d'}
    rows.nth(0).click()
    rows.nth(0).press('Control+a')
    selected(['ref','b','c','d'])
    rows.nth(0).press('Escape')
    selected(['ref'])
    rows.nth(0).press('Shift+ArrowDown')
    selected(['ref','b'])
    rows.nth(3).click(button='right')
    expect(page.get_by_role('menu',name='Paper actions')).to_be_visible()
    selected(['d'])
    page.keyboard.press('Escape')
    page.locator('#desktop-query').fill('fixture')
    expect(page.get_by_role('region',name='PDF text results')).to_be_visible()
    expect(page.get_by_role('button',name='PDF text',exact=True)).to_have_count(0)
    page.close()


def check_sidebar_and_shortcuts(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 480})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (command, args) => {
        const result = await invoke(command, args);
        if (command === 'library_snapshot') {
          result.collections[0].parent = null;
          for (let index = 0; index < 120; index++) result.collections.push({
            id: 'folder-' + index, name: 'Folder ' + index, parent: null, library: 'Fixture',
          });
        }
        return result;
      };
    """)
    page.goto(url)
    side = page.get_by_role("complementary", name="Library navigation")
    shortcuts = side.get_by_role("button", name="Keyboard shortcuts")
    expect(shortcuts).to_be_in_viewport()
    if width > 940:
        folders = side.get_by_role("region", name="Folders and saved searches")
        last = folders.get_by_role("button", name="Folder 119", exact=True)
        expect(last).to_have_count(1)
        pinned = [side.get_by_role("navigation", name="Workspace"), side.get_by_role("heading", name="Folders"),
                  side.get_by_role("button", name="Settings"), shortcuts]
        before = [control.bounding_box()["y"] for control in pinned]
        assert folders.evaluate("node => { node.scrollTop = node.scrollHeight; return node.scrollTop; }") > 0
        expect(last).to_be_in_viewport()
        assert [control.bounding_box()["y"] for control in pinned] == before
        last.click()
        expect(page.get_by_role("heading", name="Folder 119", exact=True)).to_be_visible()
        expect(last).to_be_in_viewport()
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    shortcuts.click()
    dialog = page.get_by_role("dialog", name="Keyboard shortcuts", exact=True)
    expect(dialog.get_by_role("heading", name="PDF reader")).to_be_visible()
    expect(dialog.get_by_role("heading", name="Open documents")).to_have_count(1)
    expect(dialog.get_by_role("heading", name="Map and related paper graphs")).to_have_count(1)
    expect(dialog.get_by_role("button", name="Close dialog")).to_be_in_viewport()
    assert dialog.get_by_role("region", name="Shortcut list").evaluate("node => node.scrollHeight > node.clientHeight")
    page.keyboard.press("Escape")
    expect(dialog).to_be_hidden()
    expect(shortcuts).to_be_focused()
    page.keyboard.press("F1")
    expect(dialog).to_be_visible()
    page.keyboard.press("Escape")
    if width > 940:
        side.get_by_role("button", name="Projects", exact=True).click()
    else:
        side.get_by_role("combobox", name="Library views").select_option("projects")
    expect(page.get_by_role("heading", name="Projects")).to_be_visible()
    expect(page.locator("#desktop-query")).to_have_count(0)
    page.keyboard.press("Control+k")
    expect(page.get_by_role("textbox", name="Search your library")).to_be_focused()
    page.close()

def check_full_group_map(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 650}, reduced_motion="reduce")
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = (name, args) => {
        if (name === 'research_groups') return Array.from({length: args.showAll ? 42 : 25}, (_, index) => ({
          key: 'group-' + index, label: 'Topic ' + String(index + 1),
          paper_count: index < 25 ? 4 : 1, example_paper_ids: ['ref'],
        }));
        if (name === 'research_group_papers') return ['ref'];
        return invoke(name, args);
      };
    """)
    page.goto(url)
    page.locator(".reference-tools > summary").click()
    page.get_by_role("button", name="Explore groups").click()
    graph = page.get_by_role("region", name="Research group map")
    nodes = graph.locator('[data-map-node]')
    expect(nodes).to_have_count(42)
    expect(page.get_by_role("button", name="Show all groups")).to_have_attribute("aria-pressed", "true")
    page.get_by_role("button", name="Show all groups").click()
    expect(nodes).to_have_count(25)
    page.get_by_role("button", name="Show all groups").click()
    expect(nodes).to_have_count(42)
    expect(graph.get_by_role("button", name="Topic 42", exact=True)).to_have_count(1)
    assert graph.locator('[data-map-anchor]').count() == 0
    assert graph.locator('[data-map-from]').count() > 0
    if width >= 1050:
        expect(page.get_by_role("region", name="Selected group")).to_be_hidden()
        page.locator(".map-group-browser summary").click()
        page.get_by_role("list", name="Map groups").get_by_role("button", name="Topic 42 1").click()
        expect(graph.get_by_role("button", name="Topic 42", exact=True)).to_have_attribute("aria-pressed", "true")
        expect(page.get_by_role("region", name="Selected group")).to_contain_text("Topic 42")
        expect(graph.locator(".map-neighbor")).not_to_have_count(0)
        page.get_by_role("region", name="Selected group").locator(".map-selection-more summary").click()
        page.get_by_role("region", name="Selected group").locator(".map-neighbor-row").first.click()
        expect(graph.get_by_role("button", name="Topic 42", exact=True)).to_have_attribute("aria-pressed", "false")
        graph.press("Escape")
        expect(graph.locator('[aria-pressed="true"]')).to_have_count(0)
    graph.hover(position={"x": 85, "y": 75})
    page.mouse.wheel(0, -600)
    assert graph.evaluate("(map) => map.scrollWidth > map.clientWidth && map.scrollLeft > 0")
    graph.hover(position={"x": 10, "y": 16})
    before = graph.evaluate("(map) => map.scrollLeft")
    area = graph.bounding_box()
    page.mouse.down()
    page.mouse.move(area["x"] + 37, area["y"] + 16, steps=4)
    page.mouse.up()
    assert graph.evaluate("(map) => map.scrollLeft") < before
    page.get_by_role("button", name="Fit map").click()
    assert graph.evaluate("(map) => map.scrollLeft === 0")
    page.get_by_role("button", name="List", exact=True).click()
    expect(page.get_by_role("list", name="Research groups").get_by_role("listitem")).to_have_count(42)
    page.get_by_role("button", name="Topic 42 1 paper").click()
    expect(page.get_by_role("heading", name="Topic 42", exact=True)).to_be_visible()
    page.get_by_role("button", name="Back to map").click()
    expect(page.get_by_role("button", name="Show all groups")).to_have_attribute("aria-pressed", "true")
    page.close()

def check_dense_group_map(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 700})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = (name, args) => {
        if (name === 'research_groups') return Array.from({length: args.showAll ? 2500 : 25}, (_, index) => ({
          key: 'group-' + index, label: 'Topic ' + String(index + 1),
          paper_count: 1, example_paper_ids: ['ref-' + Math.floor(index / 20)],
        })).filter(group => !args.query || group.label.toLowerCase().includes(args.query.toLowerCase()));
        return invoke(name, args);
      };
    """)
    page.goto(url)
    if width <= 940:
        page.get_by_role("combobox", name="Library views").select_option("research-map")
    else:
        page.get_by_role("button", name="Map", exact=True).click()
    graph = page.get_by_role("region", name="Research group map")
    canvas = graph.locator("canvas")
    expect(canvas).to_be_visible()
    expect(page.get_by_role("button", name="Show all groups")).to_have_attribute("aria-pressed", "true")
    expect(page.locator(".map-caption")).to_contain_text("2,500 groups")
    expect(graph.locator("[data-map-node]")).to_have_count(0)
    expect(page.get_by_role("region", name="Selected group")).to_be_hidden()
    page.locator(".map-group-browser summary").click()
    expect(page.get_by_role("list", name="Map groups").locator("li")).to_have_count(50)
    page.get_by_role("button", name="Next groups", exact=True).click()
    page.get_by_role("list", name="Map groups").get_by_role("button", name="Topic 51 1", exact=True).click()
    expect(page.get_by_role("region", name="Selected group")).to_contain_text("Topic 51")
    graph.focus()
    expect(graph).to_be_focused()
    graph.press('Shift+F10')
    expect(page.get_by_role('menu', name='Group actions').get_by_role('menuitem', name='Explore connections')).to_be_visible()
    page.keyboard.press('Escape')
    expect(graph).to_be_focused()
    assert graph.evaluate("(map) => map.scrollWidth > map.clientWidth")
    page.get_by_role("button", name="Clear selection").click()
    page.get_by_role("button", name="Fit map").click()
    canvas.hover(position={"x": 85, "y": 75})
    page.mouse.wheel(0, -600)
    assert graph.evaluate("(map) => map.scrollLeft > 0")
    assert canvas.evaluate("(canvas) => canvas.width <= canvas.parentElement.parentElement.clientWidth * 2")
    page.get_by_role("button", name="List", exact=True).click()
    expect(page.get_by_role("list", name="Research groups").locator("li")).to_have_count(100)
    page.get_by_role("button", name="Next", exact=True).click()
    expect(page.locator(".map-full-list-pager")).to_contain_text("101–200")
    page.get_by_role("button", name="Graph", exact=True).click()
    page.get_by_role("searchbox", name="Find a group").fill("Topic 2500")
    expect(graph.get_by_role("button", name="Topic 2500", exact=True)).to_be_visible()
    expect(graph.locator("canvas")).to_have_count(0)
    page.close()


def check_paper_citation_map(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 700}, reduced_motion="reduce")
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'citation_map') return {
          papers: [{id:'ref',title:'Calibration study',authors:['Ada Lovelace']},
                   {id:'second',title:'Optical method',authors:['Grace Hopper']},
                   {id:'third',title:'Unlinked paper',authors:[]}],
          edges: [{from:'ref',to:'second',attachment_id:'pdf',page:1}],
          indexed_papers: 1,
          openalex_checked: args.enrich ? 3 : 0,
          openalex_matched: args.enrich ? 3 : 0,
          openalex_eligible: 3,
          openalex_edges: args.enrich ? [{from:'ref',to:'second',work_id:'W1'},{from:'second',to:'third',work_id:'W2'}] : []
        };
        if (name === 'research_groups') return [{key:'optics',label:'Optics',paper_count:1}];
        const result = await invoke(name, args);
        if (name === 'library_snapshot') result.references.push({...result.references[0],
          id:'second',title:'Optical method',authorLists:[],authors:[],attachments:[],annotations:[]});
        return result;
      };
    """)
    page.goto(url)
    if width <= 940:
        page.get_by_role("combobox", name="Library views").select_option("research-map")
    else:
        page.get_by_role("button", name="Map", exact=True).click()
    page.get_by_role("button", name="Papers", exact=True).click()
    graph=page.get_by_role("region", name="Paper citation map")
    expect(graph.locator("[data-map-node]")).to_have_count(3)
    expect(graph.locator("[data-map-from][marker-end]")).to_have_count(1)
    expect(page.get_by_text("1 of 3 papers indexed · 1 PDF identifier link")).to_be_visible()
    expect(page.get_by_role("button", name="Index PDFs", exact=True)).to_be_visible()
    expect(page.get_by_role("region", name="Selected paper")).to_be_hidden()
    graph.get_by_role("button", name="Calibration study", exact=True).click(button="right")
    map_menu = page.get_by_role("menu", name="Paper map actions")
    expect(map_menu.get_by_role("menuitem", name="Open PDF")).to_be_visible()
    map_menu.get_by_role("menuitem", name="Explore connections").click()
    panel=page.get_by_role("region", name="Selected paper")
    expect(panel).to_contain_text("1 citation link")
    expect(panel.get_by_role("button", name="View paper")).to_be_visible()
    expect(panel).to_contain_text("Mentions")
    expect(panel.get_by_role("button", name="Open source page 1")).to_be_visible()
    panel.get_by_role("button", name="Optical method", exact=True).click()
    panel.locator(".map-selection-more summary").click()
    expect(panel).to_contain_text("Mentioned by")
    page.get_by_role("button", name="Clear selection").click()
    expect(panel).to_be_hidden()
    page.get_by_role("button", name="Show all papers").click()
    expect(graph.locator("[data-map-node]")).to_have_count(2)
    page.get_by_role("button", name="Show all papers").click()
    expect(graph.locator("[data-map-node]")).to_have_count(3)
    page.get_by_role("searchbox", name="Find a paper").fill("Calibration")
    expect(graph.locator("[data-map-node]")).to_have_count(2)
    expect(graph.locator("[data-map-from][marker-end]")).to_have_count(1)
    page.get_by_role("searchbox", name="Find a paper").fill("Unlinked")
    expect(graph.locator("[data-map-node]")).to_have_count(1)
    expect(graph.get_by_role("button", name="Unlinked paper")).to_be_visible()
    page.get_by_role("searchbox", name="Find a paper").fill("")
    expect(graph.locator("[data-map-node]")).to_have_count(3)
    page.get_by_role("button", name="Enrich with OpenAlex").click()
    expect(graph.locator("[data-map-from][marker-end]")).to_have_count(2)
    graph.get_by_role("button", name="Optical method", exact=True).click()
    panel.locator(".map-selection-more summary").click()
    expect(panel).to_contain_text("OpenAlex + PDF")
    expect(panel.get_by_role("button", name="Open in OpenAlex")).to_be_visible()
    expect(panel.get_by_role("button", name="Open source page 1")).to_be_visible()
    page.close()


def check_stats_workspace(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 650})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'research_groups') {
          const ids = args.collection ? ['ref'] : ['ref', 'second'];
          return [{key:'optics', label:'Optical calibration', paper_count:ids.length, example_paper_ids:ids}];
        }
        if (name === 'research_group_papers') return ['ref'];
        const result = await invoke(name, args);
        if (name === 'library_snapshot') result.references.push({...result.references[0],
          id:'second', title:'Sensor placement in optics', fields:{date:'2015'},
          collections:[], attachments:[], annotations:[]});
        return result;
      };
    """)
    page.goto(url)
    if width <= 940:
        page.get_by_role("combobox", name="Library views").select_option("library-stats")
    else:
        page.get_by_role("button", name="Statistics", exact=True).click()
    expect(page.locator(".stats-summary dd").first).to_have_text("2")
    expect(page.locator(".stats-decades li")).to_have_count(2)
    page.locator("#stats-scope").select_option("calibration")
    expect(page.locator(".stats-summary dd").first).to_have_text("1")
    page.get_by_role("button", name="Optical calibration 1").click()
    expect(page.locator("#map-scope")).to_have_value("calibration")
    page.get_by_role("region", name="Selected group").locator(".map-selection-more summary").click()
    expect(page.get_by_role("region", name="Selected group").get_by_role("button", name="Calibration study")).to_be_visible()
    page.get_by_role("button", name="View papers").click()
    expect(page.get_by_role("heading", name="Optical calibration", exact=True)).to_be_visible()
    page.get_by_role("button", name="Back to map").click()
    expect(page.get_by_role("region", name="Research group map")).to_be_visible()
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    page.close()

def check_library_scrollbars(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 640})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        const result = await invoke(name, args);
        if (name === 'library_snapshot') {
          const first = result.references[0];
          first.fields.abstractNote = 'Paper details and results. '.repeat(400);
          for (let i = 1; i < 30; i++) {
            result.references.push({...first, id: `paper-${i}`, title: `Test paper ${i}`});
          }
        }
        return result;
      };
    """)
    page.goto(url)
    expect(page.locator(".paper-row")).to_have_count(30)
    if width <= 940:
        page.locator(".paper-row[data-active-row]").click()
    details = page.locator(".desktop-library > .inspector")
    outer = page.locator("html")
    hidden = "rgba(0, 0, 0, 0) rgba(0, 0, 0, 0)"
    expect(details).to_be_visible()
    expect(outer).to_have_css("scrollbar-color", hidden)
    expect(details).to_have_css("scrollbar-color", hidden)

    details.hover()
    page.mouse.wheel(0, 280)
    expect(details).not_to_have_css("scrollbar-color", hidden)
    expect(outer).to_have_css("scrollbar-color", hidden)
    assert details.evaluate("(element) => element.scrollTop") > 0
    assert page.evaluate("window.scrollY") == 0
    expect(details).to_have_css("scrollbar-color", hidden)
    details.evaluate("(element) => element.scrollTop = element.scrollHeight")
    page.mouse.wheel(0, 280)
    expect(details).to_have_css("scrollbar-color", hidden)
    assert page.evaluate("window.scrollY") == 0

    if width <= 940:
        page.locator(".details-close").click()
    page.locator(".paper-row").first.hover()
    page.mouse.wheel(0, 280)
    expect(outer).not_to_have_css("scrollbar-color", hidden)
    assert page.evaluate("window.scrollY") > 0
    if width > 940:
        expect(details).to_have_css("scrollbar-color", hidden)
    else:
        expect(details).to_be_hidden()
    expect(outer).to_have_css("scrollbar-color", hidden)
    page.emulate_media(forced_colors="active")
    expect(outer).to_have_css("scrollbar-color", "auto")
    page.close()


def check_library_pdf_preview(browser, url):
    page = browser.new_page(viewport={"width": 1200, "height": 780})
    contents = pdf(0, ("0.03 0.74 0.28",))
    reply = list(len(contents).to_bytes(8, "little") + bytes(4) + contents)
    page.add_init_script(FIXTURE.replace(str(PDF_REPLY), str(reply)) + """
      window.previewLoads = [];
      localStorage.setItem('prometheia.reader.pdf', JSON.stringify({ page: 2 }));
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'open_reader_pdf' && args.preview) {
          window.previewLoads.push(args.attachment);
          if (window.previewLoads.length === 1) {
            await new Promise(resolve => { window.finishPreviewSource = resolve; });
          }
        }
        const result = await invoke(name, args);
        if (name === 'library_snapshot') {
          const base = result.references[0];
          result.references.push({...base, id: 'alternate', title: 'Alternative method',
            attachments: [{...base.attachments[0], id: 'alternate-pdf'}], annotations: []});
          result.references.push({...base, id: 'missing', title: 'Paper without a local PDF',
            attachments: [], annotations: []});
        }
        return result;
      };
    """)
    page.goto(url)
    rows = page.locator(".paper-row")
    expect(rows).to_have_count(3)
    selected = page.locator(".paper-row.selected")
    assert selected.evaluate("row => getComputedStyle(row, '::after').display === 'none'")
    assert selected.evaluate("row => getComputedStyle(row).borderTopColor === 'rgba(0, 0, 0, 0)'")
    rows.nth(1).click()
    assert rows.nth(0).evaluate("row => getComputedStyle(row, '::after').display === 'none'")
    # Browse two rows before the debounce expires.
    page.evaluate("""() => {
        document.querySelector('.paper-row[data-value="alternate"]').click();
        document.querySelector('.paper-row[data-value="ref"]').click();
    }""")
    page.wait_for_function("typeof window.finishPreviewSource === 'function'")
    assert page.evaluate("window.previewLoads") == ["pdf"]
    missing = page.locator('.paper-row[data-value="missing"]')
    missing.click()
    preview = page.get_by_role("button", name="Read paper")
    expect(preview).to_have_count(0)
    page.evaluate("window.finishPreviewSource()")
    expect(previous := page.locator('.paper-row[data-value="ref"]')).to_be_visible()
    previous.click()
    image = preview.locator("img")
    expect(image).to_be_visible()
    page.wait_for_function("document.querySelector('[data-pdf-preview] img')?.naturalWidth > 0")
    assert page.evaluate("window.previewLoads") == ["pdf", "pdf"]
    missing.click()
    previous.click()
    expect(image).to_be_visible()
    assert page.evaluate("window.previewLoads") == ["pdf", "pdf"]

    page.get_by_role("button", name="Read paper").click()
    page.wait_for_function("window.pdfLoads.length === 1")
    page.evaluate("window.finishPdf()")
    rendered = page.locator('.pdf-page[data-active-page][data-painted="true"]')
    expect(rendered).to_have_attribute("data-page", "2")
    page.get_by_role("button", name="Library", exact=True).click()
    expect(preview).to_have_count(1)
    preview.click()
    expect(rendered).to_have_attribute("data-page", "2")
    assert page.evaluate("window.pdfLoads") == ["pdf"]
    page.close()


def check_continue_reading_preview(browser, url):
    contents = pdf(0, ("0.03 0.74 0.28", "0.12 0.36 0.93"))
    reply = list(len(contents).to_bytes(8, "little") + bytes(4) + contents)

    def dominant_color(image):
        expect(image).to_be_visible()
        return image.evaluate("""async image => {
          await image.decode();
          const canvas = document.createElement('canvas');
          canvas.width = canvas.height = 1;
          const ctx = canvas.getContext('2d');
          ctx.drawImage(image, Math.floor(image.naturalWidth * .4), Math.floor(image.naturalHeight * .25),
            1, 1, 0, 0, 1, 1);
          const [red, green, blue] = ctx.getImageData(0, 0, 1, 1).data;
          return red > green && red > blue ? 'red' : green > blue ? 'green' : 'blue';
        }""")

    for saved in (False, True):
        page = browser.new_page(viewport={"width": 1200, "height": 780})
        page.add_init_script(FIXTURE.replace(str(PDF_REPLY), str(reply)) + """
          localStorage.setItem('prometheia.desktop.recent', 'ref');
          window.previewLoads = 0;
          window.releasePreviews = [];
          const invoke = window.__TAURI_INTERNALS__.invoke;
          window.__TAURI_INTERNALS__.invoke = async (name, args) => {
            if (name === 'open_reader_pdf' && args.preview) {
              window.previewLoads++;
              if (window.holdPreviews) await new Promise(resolve => window.releasePreviews.push(resolve));
            }
            const result = await invoke(name, args);
            if (name === 'library_snapshot') result.references.push({
              ...result.references[0], id: 'missing', title: 'Paper without a local PDF',
              attachments: [], annotations: [],
            });
            return result;
          };
        """ + ("""
          localStorage.setItem('prometheia.reader.pdf', JSON.stringify({ page: 2 }));
          window.holdPreviews = true;
        """ if saved else ""))
        page.goto(url)
        cover = page.locator('[data-reading-preview] img')
        inspector = page.locator('[data-pdf-preview] img')
        if not saved:
            assert dominant_color(cover) == dominant_color(inspector) == "red"
            assert page.evaluate("window.previewLoads") == 1
        else:
            page.wait_for_function("window.releasePreviews.length === 2")
            page.locator('.paper-row[data-value="missing"]').click()
            expect(inspector).to_have_count(0)
            page.evaluate("window.holdPreviews = false; window.releasePreviews.forEach(resolve => resolve())")
            assert dominant_color(cover) == "green"
            page.locator('.paper-row[data-value="ref"]').click()
            assert dominant_color(inspector) == "red"
            page.locator("[data-reading-preview]").click()
            page.wait_for_function("window.pdfLoads.length === 1")
            page.evaluate("window.finishPdf()")
            rendered = page.locator('.pdf-page[data-active-page][data-painted="true"]')
            expect(rendered).to_have_attribute("data-page", "2")
            page.get_by_role("button", name="Next page").click()
            expect(rendered).to_have_attribute("data-page", "3")
            page.get_by_role("button", name="Library", exact=True).click()
            assert dominant_color(cover) == "blue"
            assert dominant_color(inspector) == "red"
            page.get_by_role("button", name="Resume reading").click()
            expect(rendered).to_have_attribute("data-page", "3")
        page.close()


def check_compact_library(browser, url):
    page = browser.new_page(viewport={"width": 640, "height": 480})
    page.add_init_script(FIXTURE + """
      localStorage.setItem('prometheia.desktop.recent', 'ref');
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (command, args) => {
        const result = await invoke(command, args);
        if (command === 'library_snapshot') {
          const first = result.references[0];
          first.attachments.push({id:'missing', filename:'supplement.pdf', available:false, missingPdfReason:'Missing'});
          for (let i = 0; i < 50; i++) result.references.push({...first,
            id:`metadata-${i}`, title:`Study ${i}`, attachments:[], annotations:[], notes:[],
          });
        }
        return result;
      };
    """)
    page.goto(url)
    rows = page.locator('.paper-row')
    expect(rows.first).to_be_in_viewport(ratio=1)
    expect(rows.nth(1)).to_be_in_viewport(ratio=1)
    expect(rows.nth(2)).to_be_in_viewport(ratio=1)
    expect(rows.first).to_contain_text('PDF · 1 missing')
    expect(page.locator('.paper-row[tabindex="0"]')).to_have_count(1)
    details = page.get_by_role('complementary', name='Reference details')
    expect(details).to_be_hidden()
    rows.first.click()
    expect(details).to_be_visible()
    expect(details.get_by_role('heading', name='Calibration study')).to_be_focused()
    page.keyboard.press('Escape')
    expect(details).to_be_hidden()
    expect(rows.first).to_be_focused()
    page.keyboard.press('ArrowDown')
    expect(rows.nth(1)).to_be_focused()
    page.keyboard.press('Control+i')
    expect(details.get_by_role('heading', name='Study 0', exact=True)).to_be_focused()
    expect(details.get_by_role('button', name='Read paper')).to_have_count(0)
    details.get_by_role('button', name='Close reference details').click()
    expect(rows.nth(1)).to_be_focused()
    page.close()


def check_desktop_inspector_preference(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 800})
    page.add_init_script(FIXTURE)
    page.goto(url)
    panel = page.get_by_role("complementary", name="Reference details")
    expect(panel).to_be_visible()
    expect(page.get_by_role("button", name="Reference details", exact=True)).to_have_count(0)
    page.evaluate("localStorage.setItem('prometheia.desktop.reference-details', 'false')")
    page.reload()
    expect(panel).to_be_visible()
    page.keyboard.press("Control+i")
    expect(panel.get_by_role("heading", name="Calibration study")).to_be_focused()
    page.keyboard.press("Escape")
    expect(panel).to_be_visible()
    expect(page.locator(".paper-row.selected")).to_be_focused()
    search = page.get_by_role("textbox", name="Search your library")
    search.fill("nonexistent reference")
    expect(panel).to_be_hidden()
    search.fill("")
    expect(panel).to_be_visible()
    page.locator(".reference-tools > summary").click()
    expect(page.get_by_role("button", name="Duplicates")).to_be_visible()
    expect(page.get_by_role("button", name="Missing PDFs")).to_be_visible()
    page.close()


def check_adjustable_sidebars(browser, url):
    page = browser.new_page(viewport={"width": 1440, "height": 800})
    page.add_init_script(FIXTURE)
    page.goto(url)
    nav = page.get_by_role("complementary", name="Library navigation")
    details = page.get_by_role("complementary", name="Reference details")
    left = page.get_by_role("separator", name="Resize folder navigation")
    right = page.get_by_role("separator", name="Resize reference details")
    expect(left).to_be_visible()
    expect(right).to_be_visible()
    original_left = nav.bounding_box()["width"]
    original_right = details.bounding_box()["width"]
    handle = left.bounding_box()
    page.mouse.move(handle["x"] + handle["width"] / 2, 220)
    page.mouse.down()
    page.mouse.move(handle["x"] + handle["width"] / 2 + 74, 220, steps=8)
    page.mouse.up()
    assert nav.bounding_box()["width"] > original_left + 60
    right.focus()
    right.press("ArrowLeft")
    assert details.bounding_box()["width"] > original_right
    adjusted_left = nav.bounding_box()["width"]
    adjusted_right = details.bounding_box()["width"]
    page.reload()
    assert nav.bounding_box()["width"] == adjusted_left
    assert details.bounding_box()["width"] == adjusted_right
    search = page.get_by_role("textbox", name="Search your library")
    search.fill("nonexistent reference")
    expect(right).to_be_hidden()
    search.fill("")
    expect(right).to_be_visible()
    assert details.bounding_box()["width"] == adjusted_right
    page.get_by_role("button", name="Map", exact=True).click()
    expect(left).to_be_visible()
    assert nav.bounding_box()["width"] == adjusted_left
    expect(right).to_have_count(0)
    page.get_by_role("button", name="Library", exact=True).click()
    left.dblclick(position={"x":4,"y":180})
    right.dblclick(position={"x":4,"y":180})
    assert nav.bounding_box()["width"] == original_left
    assert details.bounding_box()["width"] == original_right
    page.set_viewport_size({"width": 640, "height": 800})
    expect(left).to_be_hidden()
    expect(right).to_be_hidden()
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    page.close()


def check_persistent_citation_key(browser, url):
    page = browser.new_page(viewport={"width": 1180, "height": 780})
    page.add_init_script(FIXTURE + """
      const registry = 'prometheia.linked-bibtex';
      if (!localStorage.getItem(registry)) localStorage.setItem(registry, JSON.stringify({
        keys: {ref:'Calibration2026', other:'ReservedKey'},
        links: [{path:'/tmp/linked.bib', digest:'original', collection:null}],
      }));
      window.writing = {clipboards:[], exports:[], linked:[]};
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (command, args) => {
        if (command === 'plugin:dialog|save') return '/tmp/export.bib';
        if (command === 'copy_research_content') return void window.writing.clipboards.push(args.text);
        if (command === 'save_bibtex') return void window.writing.exports.push(args.text);
        if (command === 'update_linked_bibtex') {
          window.writing.linked.push(args.text);
          return `digest-${window.writing.linked.length}`;
        }
        return invoke(command, args);
      };
    """)
    page.goto(url)
    cite = page.get_by_role('button', name='Cite', exact=True)
    cite.click()
    form = page.get_by_role('dialog', name='Cite reference')
    form.get_by_text('Citation key & export', exact=True).click()
    key = form.get_by_label('Citation key')
    expect(key).to_have_value('Calibration2026')
    key.fill('reservedkey')
    expect(form.get_by_role('button', name='Copy selected citation syntax')).to_be_disabled()
    form.get_by_role('button', name='Save key').click()
    expect(form.get_by_role('status')).to_contain_text('already reserved')
    key.fill('Lovelace-optics')
    key.press('Enter')
    expect(form.get_by_role('status')).to_have_text('Citation key saved.')
    page.wait_for_function("window.writing.linked.some(text => text.includes('{Lovelace-optics,'))")
    form.get_by_label('Copy as').select_option('latex')
    form.get_by_role('button', name='Copy selected citation syntax').click()
    page.wait_for_function("window.writing.clipboards.length === 1")
    assert page.evaluate('window.writing.clipboards[0]') == r'\cite{Lovelace-optics}'
    form.get_by_role('button', name='Export reference').click()
    page.get_by_role('button', name='Export', exact=True).click()
    page.wait_for_function("window.writing.exports[0]?.includes('{Lovelace-optics,')")
    page.reload()
    cite.click()
    form.get_by_text('Citation key & export', exact=True).click()
    expect(key).to_have_value('Lovelace-optics')
    page.keyboard.press('Escape')
    page.locator(".reference-tools > summary").click()
    page.get_by_role('button', name='Export references', exact=True).click()
    page.get_by_role('button', name='Export', exact=True).click()
    page.wait_for_function("window.writing.exports[0]?.includes('{Lovelace-optics,')")
    page.close()


def check_library_double_click(browser, url):
    page = browser.new_page(viewport={"width": 1200, "height": 780})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        const result = await invoke(name, args);
        if (name === 'library_snapshot') result.references.push({
          ...result.references[0], id: 'missing', title: 'Paper without a local PDF',
          attachments: [{ id: 'missing-pdf', filename: 'missing.pdf', available: false }], annotations: [],
        });
        return result;
      };
    """)
    page.goto(url)
    missing = page.get_by_role("button", name="Paper without a local PDF", exact=False)
    missing.dblclick()
    expect(missing).to_have_attribute("aria-pressed", "true")
    expect(page.locator("#toast")).to_have_text("No PDF available for this paper.")
    assert page.evaluate("window.pdfLoads.length") == 0
    page.locator('.paper-row[data-value="ref"]').dblclick()
    page.wait_for_function("window.pdfLoads.length === 1")
    page.evaluate("window.finishPdf()")
    expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-document", "pdf")
    page.close()


def check_reader_attachments(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 720})
    page.add_init_script(FIXTURE + """
      (() => {
        const invoke = window.__TAURI_INTERNALS__.invoke;
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          if (name === 'open_reader_pdf' && args.attachment === 'unreadable') throw 'File is invalid';
          const result = await invoke(name, args);
          if (name === 'library_snapshot') {
            const files = result.references[0].attachments;
            files[1].filename = 'appendix — detailed methods and calibration results.pdf';
            files[1].available = !localStorage.getItem('fixture.removeAppendix');
            files.push({id:'unreadable', title:'Damaged PDF', filename:'damaged.pdf', available:true});
            files.push({id:'missing', title:'Missing PDF', filename:'unavailable.pdf', available:false});
          }
          return result;
        };
      })();
    """)
    page.goto(url)
    paper = page.locator(".paper-row.selected")
    paper.press("Control+Enter")
    page.wait_for_function("window.pdfLoads.length === 1")
    page.evaluate("window.finishPdf()")
    rendered = page.locator('.pdf-page[data-active-page][data-painted="true"]')
    expect(rendered).to_have_attribute("data-document", "pdf")
    picker = page.get_by_role("combobox", name="PDF attachment")
    expect(picker.locator("option")).to_have_count(3)

    picker.select_option("appendix")
    expect(picker).to_be_focused()
    page.wait_for_function("window.pdfLoads.length === 2")
    page.evaluate("window.finishPdf()")
    expect(rendered).to_have_attribute("data-document", "appendix")
    stage = page.get_by_role("main", name="PDF reading area")
    stage.press("End")
    expect(rendered).to_have_attribute("data-page", "2")

    picker.select_option("pdf")
    expect(rendered).to_have_attribute("data-document", "pdf")
    expect(rendered).to_have_attribute("data-page", "1")
    picker.select_option("appendix")
    expect(rendered).to_have_attribute("data-document", "appendix")
    expect(rendered).to_have_attribute("data-page", "2")
    assert page.evaluate("window.pdfLoads") == ["pdf", "appendix"]

    picker.select_option("unreadable")
    expect(page.get_by_text("File is invalid", exact=True)).to_be_visible()
    expect(page.get_by_role("button", name="Retry", exact=True)).to_be_focused()
    page.get_by_role("button", name="Library", exact=True).click()
    resume = page.get_by_role("button", name="Resume reading")
    expect(resume).to_have_attribute("data-value", "appendix")
    expect(page.locator('[data-desktop="open-file"][data-value="appendix"]').first).to_have_attribute("data-value", "appendix")
    resume.click()
    expect(rendered).to_have_attribute("data-document", "appendix")
    expect(rendered).to_have_attribute("data-page", "2")
    page.get_by_role("button", name="Library", exact=True).click()
    page.reload()
    expect(resume).to_have_attribute("data-value", "appendix")
    paper.press("Control+Enter")
    page.wait_for_function("window.pdfLoads.length === 1")
    assert page.evaluate("window.pdfLoads") == ["appendix"]
    page.evaluate("window.finishPdf()")
    expect(rendered).to_have_attribute("data-document", "appendix")
    expect(rendered).to_have_attribute("data-page", "2")
    page.get_by_role("button", name="Library", exact=True).click()
    page.evaluate("localStorage.setItem('fixture.removeAppendix', 'true')")
    page.reload()
    expect(resume).to_have_attribute("data-value", "pdf")
    page.close()


def check_folder_actions(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 720})
    page.add_init_script(FIXTURE + """
      (() => {
        const invoke = window.__TAURI_INTERNALS__.invoke;
        let parent = null;
        let deleted = false;
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          if (name === 'move_collection') {
            if (args.folder !== 'calibration') throw 'Unexpected folder';
            parent = args.parent;
            return null;
          }
          if (name === 'delete_collection') {
            if (args.folder !== 'calibration') throw 'Unexpected folder';
            deleted = true;
            return parent;
          }
          const snapshot = await invoke(name, args);
          if (name === 'library_snapshot') {
            snapshot.collections = [
              {id:'archive', name:'Archive', library:'Fixture', parent:null},
              {id:'subfolder', name:'Subfolder', library:'Fixture', parent:deleted ? parent : 'calibration'},
              ...deleted ? [] : [{id:'calibration', name:'Calibration', library:'Fixture', parent}],
            ];
            if (deleted) snapshot.references[0].collections = [];
          }
          return snapshot;
        };
      })();
    """)
    page.goto(url)
    views = page.get_by_role("combobox", name="Library views")
    if width <= 940:
        views.select_option("calibration")
    else:
        page.get_by_role("complementary", name="Library navigation").get_by_role("button", name="Calibration", exact=True).click()
    actions = page.locator(".folder-actions summary")
    actions.press("Enter")
    page.get_by_role("button", name="Move folder", exact=True).click()
    move = page.get_by_role("dialog", name="Move folder")
    destination = move.get_by_label("Destination")
    expect(destination).to_be_focused()
    expect(destination.locator("option")).to_have_text(["Library root", "Archive"])
    destination.select_option("archive")
    move.get_by_role("button", name="Move folder").click()
    expect(move).to_be_hidden()
    expect(page.get_by_role("navigation", name="Folder path").get_by_role("button", name="Go to Archive")).to_be_visible()

    actions.press("Enter")
    page.get_by_role("button", name="Delete folder", exact=True).click()
    delete = page.get_by_role("dialog", name="Delete folder")
    expect(delete.get_by_text("Its papers", exact=False)).to_be_visible()
    expect(delete.get_by_role("button", name="Cancel")).to_be_focused()
    page.keyboard.press("Escape")
    expect(actions).to_be_focused()
    actions.press("Enter")
    page.get_by_role("button", name="Delete folder", exact=True).click()
    delete.get_by_role("button", name="Delete folder").click()
    expect(page.get_by_role("heading", name="Archive", exact=True)).to_be_visible()
    expect(page.get_by_role("list", name="Subfolders").get_by_role("button", name="Subfolder")).to_be_visible()
    if width <= 940:
        views.select_option("library")
    else:
        page.get_by_role("button", name="Library", exact=True).click()
    expect(page.locator(".paper-row").filter(has_text="Calibration study")).to_be_visible()
    page.close()


def check_safe_filing(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 780})
    page.add_init_script(FIXTURE + """
      (() => {
        let folders = ['calibration'];
        const receipt = {changed:1};
        const invoke = window.__TAURI_INTERNALS__.invoke;
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          if (name === 'file_references') {
            folders.push(args.collection);
            return 1;
          }
          if (name === 'move_references_between_collections') {
            folders = folders.filter(folder => folder !== args.source);
            return receipt;
          }
          if (name === 'undo_folder_move') {
            folders.push('calibration');
            return null;
          }
          const data = await invoke(name, args);
          if (name === 'library_snapshot') {
            data.collections.push({id:'manuscript',name:'Manuscript',library:'Fixture',parent:null});
            data.references[0].collections = folders;
          }
          return data;
        };
      })();
    """)
    page.goto(url)
    sidebar = page.get_by_role("complementary", name="Library navigation")
    sidebar.get_by_role("button", name="Calibration", exact=True).click()
    details = page.get_by_role("complementary", name="Reference details")
    file = details.get_by_role("button", name="File paper", exact=True)
    file.click()
    dialog = page.get_by_role("dialog", name="File from Calibration")
    expect(dialog.get_by_label("Action")).to_have_value("add")
    dialog.get_by_label("Destination").select_option("manuscript")
    dialog.get_by_role("button", name="Add to folder").click()
    expect(details.get_by_role("button", name="Manuscript", exact=True)).to_be_visible()
    file.click()
    dialog.get_by_label("Action").select_option("move")
    expect(dialog.get_by_text("The selected paper will leave", exact=False)).to_be_visible()
    dialog.get_by_label("Destination").select_option("manuscript")
    dialog.get_by_role("button", name="Move papers").click()
    expect(page.locator(".paper-row")).to_have_count(0)
    page.get_by_role("button", name="Undo folder move").click()
    expect(page.locator(".paper-row")).to_have_count(1)
    expect(details.get_by_role("button", name="Manuscript", exact=True)).to_be_visible()
    page.close()


def check_reader_breakpoint(browser, url):
    page = browser.new_page(viewport={"width": 1200, "height": 780})
    page.add_init_script(FIXTURE)
    page.goto(url)
    page.locator(".paper-row.selected").press("Control+Enter")
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    rendered = page.locator('.pdf-page[data-active-page][data-painted="true"]')
    expect(rendered).to_have_attribute("data-page", "1")
    panel = page.locator("#reader-annotations")
    expect(panel).to_be_visible()
    page.set_viewport_size({"width": 760, "height": 650})
    expect(panel).to_be_hidden()
    expect(page.locator("#pdf-zoom")).to_have_value("width")
    page.get_by_role("button", name="Annotations and notes").click()
    expect(panel).to_be_visible()
    page.set_viewport_size({"width": 1200, "height": 780})
    expect(rendered).to_have_attribute("data-page", "1")
    expect(panel).to_be_visible()
    expect(page.locator("#pdf-zoom")).to_have_value("1")
    page.close()


def check_collection_removal(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 720})
    page.add_init_script(FIXTURE + """
      (() => {
        const invoke = window.__TAURI_INTERNALS__.invoke;
        const removed = new Set();
        window.collectionRemovals = [];
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          if (name === 'remove_references_from_collection') return new Promise(resolve => {
            window.collectionRemovals.push(args);
            window.finishRemoval = () => {
              args.references.forEach(id => removed.add(id));
              resolve(args.references.length);
            };
          });
          const response = await invoke(name, args);
          if (name === 'library_snapshot') {
            const base = response.references[0];
            response.collections.push({id:'archive', name:'Archive', library:'Fixture'});
            response.references.push({...base, id:'other', title:'Sensor drift study', attachments:[], annotations:[]});
            for (const reference of response.references) {
              reference.collections = removed.has(reference.id) ? ['archive'] : ['calibration','archive'];
            }
          }
          return response;
        };
      })();
    """)
    page.goto(url)
    collection = page.get_by_role("complementary", name="Library navigation").get_by_role("button", name="Calibration", exact=True)
    views = page.get_by_role("combobox", name="Library views")
    if width <= 940:
        views.select_option("calibration")
    else:
        collection.click()
    expect(page.get_by_role("heading", name="Calibration", exact=True)).to_be_visible()
    page.locator(".reference-tools summary").click()
    page.get_by_role("button", name="Select papers", exact=True).click()
    actions = page.locator(".reference-tools summary")
    actions.click()
    remove = page.locator(".reference-tools").get_by_role("button", name="Remove from folder", exact=True)
    expect(remove).to_be_disabled()
    actions.click()
    page.get_by_role("textbox", name="Search your library").fill("study")
    actions.click()
    page.get_by_role("button", name="Select all results", exact=True).click()
    expect(page.locator("#selection-count")).to_have_text("2 selected")
    actions.click()
    remove.press("Enter")
    dialog = page.get_by_role("dialog", name="Remove from collection")
    expect(dialog.get_by_text("Remove 2 references from Calibration?")).to_be_visible()
    cancel = dialog.get_by_role("button", name="Cancel")
    expect(cancel).to_be_focused()
    cancel.press("Enter")
    expect(dialog).to_be_hidden()
    expect(actions).to_be_focused()
    assert page.evaluate("window.collectionRemovals") == []

    actions.click()
    remove.press("Enter")
    confirm = dialog.get_by_role("button", name="Remove references")
    bounds = dialog.bounding_box()
    button_bounds = confirm.bounding_box()
    assert button_bounds["x"] + button_bounds["width"] <= bounds["x"] + bounds["width"]
    confirm.click()
    expect(dialog.get_by_role("button", name="Removing…")).to_be_disabled()
    page.keyboard.press("Escape")
    expect(dialog).to_be_visible()
    assert page.evaluate("window.collectionRemovals") == [
        {"references": ["ref", "other"], "collection": "calibration"}
    ]
    page.evaluate("window.finishRemoval()")
    expect(dialog).to_be_hidden()
    expect(page.get_by_text("Removed 2 references from Calibration.")).to_be_visible()
    expect(page.locator(".paper-row")).to_have_count(0)
    expect(page.locator("#desktop-query")).to_be_focused()
    if width <= 940:
        views.select_option("archive")
    else:
        page.get_by_role("complementary", name="Library navigation").get_by_role("button", name="Archive", exact=True).click()
    expect(page.locator(".paper-row")).to_have_count(2)
    if width <= 940:
        page.locator(".paper-row[data-active-row]").click()
    expect(page.get_by_role("button", name="Calibration PDF", exact=True)).to_be_visible()
    page.close()


def check_arxiv_download(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 800})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      let attached = false;
      window.arxivRequests = [];
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'research_action' && args.action.type === 'downloadArxivPdf') {
          window.arxivRequests.push(args.action.reference);
          if (window.arxivRequests.length === 1) throw 'No confirmed arXiv version was found for this DOI.';
          attached = true;
          return true;
        }
        const result = await invoke(name, args);
        if (name === 'library_snapshot') {
          result.references[0].fields.DOI = '10.48550/arxiv.2305.18290';
          if (!attached) result.references[0].attachments = [];
        }
        return result;
      };
    """)
    page.goto(url)
    download = page.get_by_role("button", name="Download arXiv PDF")
    expect(download).to_be_visible()
    download.click()
    expect(download).to_be_enabled()
    download.click()
    expect(page.get_by_role("button", name="Read paper")).to_be_visible()
    expect(download).to_have_count(0)
    assert page.evaluate("window.arxivRequests") == ["ref", "ref"]
    page.close()


def check_arxiv_batch_download(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 800})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      const attached = new Set();
      window.arxivBatchRequests = [];
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'research_action' && args.action.type === 'downloadArxivPdf') {
          const id = args.action.reference;
          window.arxivBatchRequests.push(id);
          if (id === 'missing') throw 'No confirmed arXiv version was found for this DOI.';
          if (id === 'slow') await new Promise(resolve => { window.finishArxiv = resolve; });
          attached.add(id);
          return true;
        }
        const result = await invoke(name, args);
        if (name === 'library_snapshot') {
          const base = result.references[0];
          const create = (id, title, doi) => ({...base, id, title,
            fields:{date:'2025', DOI:doi}, annotations:[],
            attachments: attached.has(id) ? [{...base.attachments[0], id:'pdf-'+id}] : []});
          result.references.push(
            create('success','Alpha available','10.48550/arxiv.2305.18290'),
            create('missing','Beta unavailable','10.1234/unknown'),
            create('later','Gamma available','10.48550/arxiv.2305.18291'),
            create('no-doi','No identifier',''),
            create('slow','Z slow download','10.48550/arxiv.2305.18292'),
            create('last','ZZ last download','10.48550/arxiv.2305.18293')
          );
        }
        return result;
      };
    """)
    page.goto(url)
    rows = page.locator('.paper-row')
    expect(rows).to_have_count(7)
    page.locator('[data-desktop=sort-column][data-value=Title]').click()
    rows.filter(has_text='Alpha available').click()
    rows.filter(has_text='No identifier').click(modifiers=['Shift'])
    rows.filter(has_text='Alpha available').click(button='right')
    menu = page.get_by_role('menu')
    menu.get_by_role('menuitem', name='Download arXiv PDFs').click()
    dialog = page.get_by_role('dialog', name='Download arXiv PDFs')
    expect(dialog.get_by_role('button', name='Done')).to_be_visible()
    expect(dialog.get_by_role('status')).to_have_text('3 of 3 checked · 2 attached · 1 unavailable or failed')
    expect(dialog.get_by_text('2 selected papers skipped', exact=False)).to_be_visible()
    dialog.get_by_text('View unavailable PDFs and errors').click()
    expect(dialog.get_by_text('Beta unavailable')).to_be_visible()
    assert page.evaluate('window.arxivBatchRequests') == ['success','missing','later']
    dialog.get_by_role('button', name='Done').click()
    rows.filter(has_text='Alpha available').click()
    expect(page.get_by_role('button', name='Read paper')).to_be_visible()

    rows.filter(has_text='Beta unavailable').click()
    rows.filter(has_text='Z slow download').click(modifiers=['Control'])
    rows.filter(has_text='ZZ last download').click(modifiers=['Control'])
    rows.filter(has_text='Beta unavailable').click(button='right')
    menu.get_by_role('menuitem', name='Download arXiv PDFs').click()
    page.wait_for_function('window.finishArxiv !== undefined')
    dialog.get_by_role('button', name='Stop after current paper').click()
    page.evaluate('window.finishArxiv()')
    expect(dialog.get_by_role('button', name='Done')).to_be_visible()
    expect(dialog.get_by_role('status')).to_have_text('2 of 3 checked · 1 attached · 1 unavailable or failed')
    expect(dialog.get_by_text('1 paper left unchecked.')).to_be_visible()
    assert 'last' not in page.evaluate('window.arxivBatchRequests')
    dialog.get_by_role('button', name='Done').click()
    page.close()


def check_reference_deletion(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 800})
    page.add_init_script(FIXTURE + """
      (() => {
        const invoke = window.__TAURI_INTERNALS__.invoke;
        let removed = false;
        const deleted = new Set();
        window.deletionRequests = [];
        window.singleRemovalRequests = [];
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          if (name === 'remove_references_from_collection') {
            window.singleRemovalRequests.push(args);
            removed = true;
            return args.references.length;
          }
          if (name === 'delete_references') {
            window.deletionRequests.push(args.references);
            args.references.forEach(id => deleted.add(id));
            return args.references.length;
          }
          const response = await invoke(name, args);
          if (name === 'library_snapshot') {
            const base = response.references[0];
            response.references.push({...base, id:'other', title:'Other paper', attachments:[], annotations:[]});
            if (removed) base.collections = [];
            response.references = response.references.filter(row => !deleted.has(row.id));
          }
          return response;
        };
      })();
    """)
    page.goto(url)
    nav = page.get_by_role("complementary", name="Library navigation")
    nav.get_by_role("button", name="Calibration", exact=True).click()
    page.locator('.paper-row[data-value="ref"]').click()
    page.locator('.paper-actions > summary').click()
    page.get_by_role("button", name="Remove from folder").click()
    dialog = page.get_by_role("dialog", name="Remove from collection")
    dialog.get_by_role("button", name="Remove reference").click()
    expect(page.locator('.paper-row[data-value="ref"]')).to_have_count(0)
    nav.get_by_role("button", name="Library", exact=True).click()
    expect(page.locator('.paper-row[data-value="ref"]')).to_be_visible()
    page.locator('.paper-row[data-value="ref"]').click()
    page.locator('.paper-actions > summary').click()
    page.get_by_role("button", name="Delete from library").click()
    dialog = page.get_by_role("dialog", name="Delete from library")
    expect(dialog.get_by_role("button", name="Cancel")).to_be_focused()
    dialog.get_by_role("button", name="Cancel").click()
    assert page.evaluate("window.deletionRequests") == []
    page.locator('.paper-actions > summary').click()
    page.get_by_role("button", name="Delete from library").click()
    dialog.get_by_role("button", name="Delete reference").click()
    expect(page.locator('.paper-row[data-value="ref"]')).to_have_count(0)
    expect(page.locator('.paper-row[data-value="other"]')).to_be_visible()
    page.locator(".reference-tools summary").click()
    page.get_by_role("button", name="Select papers", exact=True).click()
    actions = page.locator(".reference-tools summary")
    actions.click()
    deletion = page.locator(".reference-tools").get_by_role("button", name="Delete from library", exact=True)
    expect(deletion).to_be_disabled()
    page.get_by_role("button", name="Select all results", exact=True).click()
    actions.click()
    deletion.click()
    dialog.get_by_role("button", name="Delete reference").click()
    expect(page.locator('.paper-row')).to_have_count(0)
    assert page.evaluate("window.deletionRequests") == [["ref"], ["other"]]
    page.close()


def check_formatted_bibliography(browser, url, width):
    page = browser.new_page(viewport={"width": width, "height": 720})
    page.add_init_script(FIXTURE + """
      (() => {
        const invoke = window.__TAURI_INTERNALS__.invoke;
        window.copiedBibliographies = [];
        Object.defineProperty(navigator.clipboard, 'write', { value: async ([item]) => {
          if (innerWidth < 700) throw new Error('Rich clipboard unavailable');
          window.copiedBibliographies.push({
            text: await (await item.getType('text/plain')).text(),
            html: await (await item.getType('text/html')).text(),
          });
        }});
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          if (name === 'copy_research_content') {
            window.copiedBibliographies.push({text:args.text});
            return null;
          }
          const result = await invoke(name, args);
          if (name === 'library_snapshot') {
            const base = result.references[0];
            base.fields.citationKey = 'same';
            base.fields.publicationTitle = 'Calibration Quarterly';
            result.references.push({...base, id:'older', title:'Sensor drift study',
              authors:['Marie Curie'], creators:[{given:'Marie',family:'Curie',role:'author'}],
              fields:{date:'2025',citationKey:'same'}, attachments:[], annotations:[]});
            result.references.push({...base, id:'note', title:'Unpublished private note', kind:'note',
              fields:{date:'2025'}, attachments:[], annotations:[]});
          }
          return result;
        };
      })();
    """)
    page.goto(url)
    page.locator(".reference-tools summary").click()
    page.get_by_role("button", name="Select all results", exact=True).click()
    opener = page.locator(".reference-tools summary")
    export = page.get_by_role("button", name="Export selection")
    dialog = page.get_by_role("dialog", name="Export references")
    style = dialog.get_by_role("combobox", name="Citation style")

    opener.press("Enter")
    export.press("Enter")
    dialog.get_by_role("combobox", name="Format").select_option("formatted")
    # Cancel in the same event loop turn, before the worker can write.
    dialog.evaluate("""dialog => {
      dialog.querySelector('button[type="submit"]').click();
      dialog.querySelector('footer [data-desktop="close"]').click();
    }""")
    expect(dialog).to_be_hidden()
    assert page.evaluate("window.copiedBibliographies") == []
    expect(opener).to_be_focused()

    preferred = "apa"
    for index, template in enumerate(("apa", "harvard1", "vancouver"), start=1):
        opener.press("Enter")
        export.press("Enter")
        format_picker = dialog.get_by_role("combobox", name="Format")
        expect(format_picker).to_have_value("bibtex")
        format_picker.select_option("formatted")
        expect(format_picker).to_be_focused()
        expect(style).to_have_value(preferred)
        style.select_option(template)
        preferred = template
        dialog.get_by_role("button", name="Copy bibliography").press("Enter")
        page.wait_for_function(f"window.copiedBibliographies.length === {index}")
        expect(dialog).to_be_hidden()
        expect(opener).to_be_focused()
        result = page.evaluate("window.copiedBibliographies.at(-1)")
        text = result["text"]
        assert "Private note" not in text and "private note" not in text
        assert text.count("Calibration study") == text.count("Sensor drift study") == 1
        if template == "vancouver":
            assert text.startswith("1. Lovelace A.") and "\n2. Curie M." in text
        else:
            assert text.startswith("Curie, M. (2025)")
            assert text.index("Sensor drift study") < text.index("Calibration study")
        if width >= 700:
            assert "csl-entry" in result["html"]
            if template == "vancouver":
                assert "1. Lovelace A." in result["html"] and "csl-left-margin" not in result["html"]
            else:
                assert "<i>Calibration Quarterly</i>" in result["html"]
        else:
            assert list(result) == ["text"]
    page.close()


def check_related_map(browser, url, width, height):
    page = browser.new_page(viewport={"width": width, "height": height},
                            reduced_motion="reduce" if width < 600 else "no-preference")
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      const seed = { id: 'ref', title: 'Calibration study', authors: ['Ada Lovelace'] };
      const neighbors = [
        'Sensor drift study', 'Longitudinal camera calibration', 'Optical fixture reliability',
        'Matching methods under variable light', 'Independent lab calibration',
        'Testing sensor alignment', 'Calibration across instruments', 'Reference sensor stability',
      ].map((title, index) => ({ id: 'neighbor-' + index, title, authors: ['Ada Lovelace'] }));
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name !== 'related_papers') return invoke(name, args);
        const first = args.seedId === seed.id;
        const papers = first ? [seed, ...neighbors] : [neighbors[0], seed];
        return {
          papers,
          edges: papers.slice(1).map(paper => ({
            from: args.seedId, to: paper.id, shared_authors: ['Ada Lovelace'],
            shared_tags: [], shared_topics: ['calibration'], shared_terms: [],
          })),
          groups: first ? [{ kind: 'topic', label: 'Sensor drift', paper_ids: [neighbors[0].id] }] : [],
        };
      };
    """)
    page.goto(url)
    if width <= 940:
        page.locator(".paper-row[data-active-row]").click()
    page.get_by_role("button", name="Related papers", exact=True).click()
    dialog = page.get_by_role("dialog")
    graph = dialog.get_by_role("region", name="Related paper map")
    neighbor = graph.get_by_role("button", name="Sensor drift study", exact=True)
    expect(graph.get_by_role("button")).to_have_count(9)
    expect(dialog.get_by_role("button", name="Map", exact=True)).to_have_attribute("aria-pressed", "true")
    if width >= 600:
        neighbor.scroll_into_view_if_needed()
        bounds = neighbor.bounding_box()
        start_x, start_y = bounds["x"] + bounds["width"] / 2, bounds["y"] + bounds["height"] / 2
        page.mouse.move(start_x, start_y)
        page.mouse.down()
        page.mouse.move(start_x + 45, start_y + 20, steps=7)
        dragged_x = neighbor.evaluate("node => parseFloat(node.style.left)")
        assert dragged_x > 54
        assert graph.evaluate("""el => {
            const node = el.querySelector('[data-map-node="1"]');
            const line = el.querySelector('[data-map-edge="1"]');
            const equalPercent = (end, point) => Math.abs(parseFloat(end) - parseFloat(point)) < .01;
            return equalPercent(line.getAttribute('x2'), node.style.left) &&
                equalPercent(line.getAttribute('y2'), node.style.top);
        }""")
        page.mouse.up()
        expect(neighbor).to_have_attribute("aria-pressed", "false")
        page.wait_for_function("""x =>
            parseFloat(document.querySelector('[data-map-node="1"]').style.left) < x - 2
        """, arg=dragged_x)
    else:
        initial = neighbor.evaluate("node => node.style.cssText")
        page.evaluate("() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))")
        assert neighbor.evaluate("node => node.style.cssText") == initial
    neighbor.press("Enter")
    expect(neighbor).to_have_attribute("aria-pressed", "true")
    expect(neighbor).to_be_focused()
    expect(dialog.get_by_role("heading", name="Sensor drift study")).to_be_visible()
    expect(dialog.locator(".paper-map-details")).to_contain_text("Topic calibration")
    expect(graph.locator(".map-edge-active")).to_have_count(1)
    graph.press("=")
    assert graph.evaluate("el => el.scrollWidth > el.clientWidth && el.scrollLeft > 0")
    graph.press("0")
    assert graph.evaluate("el => el.scrollWidth === el.clientWidth")
    dialog.locator("#related-group").select_option("0")
    expect(graph.get_by_role("button")).to_have_count(2)
    expect(dialog.locator("#related-group")).to_be_focused()
    dialog.get_by_role("button", name="List", exact=True).press("Enter")
    expect(graph).to_have_count(0)
    expect(dialog.get_by_role("list", name="Connected papers").get_by_role("listitem")).to_have_count(1)
    dialog.get_by_role("button", name="Map", exact=True).press("Enter")
    expect(graph.get_by_role("button")).to_have_count(2)
    neighbor.press("Enter")
    dialog.get_by_role("button", name="Explore from here").press("Enter")
    expect(graph.get_by_role("button", name="Sensor drift study")).to_have_attribute("aria-pressed", "true")
    dialog.get_by_role("button", name="Previous paper").press("Enter")
    expect(graph.get_by_role("button", name="Calibration study")).to_have_attribute("aria-pressed", "true")
    assert dialog.evaluate("d => d.scrollWidth === d.clientWidth && d.scrollHeight === d.clientHeight")
    page.close()


def check_citing_dialog(browser, url, width, height):
    page = browser.new_page(viewport={"width": width, "height": height})
    page.add_init_script(FIXTURE.replace("fields: {date:", "fields: {DOI:'10.1234/seed', date:", 1) + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'related_papers') return {
          papers: [{id: args.seedId, title: 'Calibration study', authors: []}], edges: [], groups: []
        };
        if (name === 'citing_works') return {
          seed: 'W1', total: 12, results: Array.from({length: 12}, (_, i) => ({
            id: 'W' + (i + 2), title: 'Longitudinal outcomes in optical calibration ' + (i + 1),
            doi: '10.1234/follow-up-' + (i + 1), authors: ['Ada Lovelace'], year: 2026,
          }))
        };
        return invoke(name, args);
      };
    """)
    page.goto(url)
    if width <= 940:
        page.locator(".paper-row[data-active-row]").click()
    page.get_by_role("button", name="Related papers", exact=True).click()
    dialog = page.get_by_role("dialog")
    dialog.get_by_role("button", name="Cited by", exact=True).click()
    expect(dialog.get_by_role("listitem")).to_have_count(12)
    for action, scroll_area in (("Done", ".paper-graph-body"), ("Add reference", ".reference-editor-body")):
        body = dialog.locator(scroll_area)
        footer = dialog.locator("footer")
        bounds = footer.bounding_box()
        assert bounds["y"] + bounds["height"] <= height
        assert dialog.evaluate("d => d.scrollHeight === d.clientHeight")
        body.hover()
        page.mouse.wheel(0, 400)
        page.wait_for_function("selector => document.querySelector(selector).scrollTop > 0", arg=scroll_area)
        expect(footer.get_by_role("button", name=action)).to_be_in_viewport()
        assert footer.bounding_box() == bounds
        if action == "Done":
            dialog.get_by_role("button", name="Review and add").last.press("Enter")
            expect(dialog.get_by_role("heading", name="Add reference")).to_be_visible()
            dialog.get_by_text("Publication details", exact=True).click()
    page.close()


def check_compact_reader(browser, url, width, height):
    page = browser.new_page(viewport={"width": width, "height": height})
    label = "Supporting information for independent optical calibration across several instruments " * 3
    labeled_pdf = pdf(0, page_label=label)
    reply = list(len(labeled_pdf).to_bytes(8, "little") + bytes(4) + labeled_pdf)
    page.add_init_script(FIXTURE.replace(str(PDF_REPLY), str(reply)))
    page.goto(url)
    page.locator(".paper-row.selected").press("Control+Enter")
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    painted = page.locator('.pdf-page[data-active-page][data-painted="true"]')
    expect(painted).to_be_visible()
    status = page.locator(".reader-page-status")
    expect(status).to_have_attribute("title", f"Go to page. Page 1 of 1 · {label}1")
    stage = page.locator(".reader-stage")
    navigation = page.get_by_role("group", name="Page navigation")
    zoom_controls = page.get_by_role("group", name="Zoom controls")
    expect(navigation.get_by_role("button", name="Next page")).to_be_visible()
    expect(zoom_controls.get_by_role("combobox", name="PDF zoom")).to_be_visible()
    toggle = page.get_by_role("button", name="Annotations and notes")
    panel = page.locator("#reader-annotations")
    if not panel.is_visible():
        toggle.press("Enter")
    open_width = stage.evaluate("s => s.clientWidth")
    canvas = painted.locator("canvas").element_handle()
    toggle.press("Enter")
    expect(toggle).to_have_attribute("aria-expanded", "false")
    expect(toggle).to_be_focused()
    expect(panel).to_be_hidden()
    expect(painted).to_have_attribute("data-page", "1")
    assert canvas.evaluate("canvas => canvas === document.querySelector('.pdf-page[data-active-page] canvas')")
    if width > 960 and height > 560:
        assert stage.evaluate("s => s.clientWidth") > open_width
    toggle.press("Enter")
    expect(toggle).to_have_attribute("aria-expanded", "true")
    expect(panel).to_be_visible()
    assert stage.evaluate("s => s.clientWidth") == open_width
    assert stage.evaluate("s => s.scrollWidth === s.clientWidth")
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    assert page.evaluate("document.documentElement.scrollHeight === innerHeight")
    expect(page.get_by_role("button", name="Zoom in")).to_be_in_viewport(ratio=1)
    zoom = page.get_by_role("combobox", name="PDF zoom")
    zoom.select_option("2")
    expect(painted).to_be_visible()
    assert stage.evaluate("s => { s.scrollLeft = 50; return s.scrollLeft === 50; }")
    zoom.select_option("width")
    expect(painted).to_be_visible()
    assert stage.evaluate("s => s.scrollWidth === s.clientWidth")
    toggle.press("Enter")
    expect(painted).to_be_visible()
    assert stage.evaluate("s => s.scrollWidth === s.clientWidth")
    preference = "prometheia.desktop.annotations-open" + (".compact" if width <= 960 or height <= 560 else "")
    assert page.evaluate("key => localStorage.getItem(key)", preference) == "false"
    toggle.press("Enter")
    expect(painted).to_be_visible()
    expect(panel).to_be_visible()
    page.get_by_role("button", name="Find in PDF").press("Enter")
    zoom.select_option("page")
    expect(painted).to_be_visible()
    if width <= 960 or height <= 560:
        assert stage.bounding_box()["y"] + stage.bounding_box()["height"] <= panel.bounding_box()["y"] + 1
        assert painted.bounding_box()["height"] > 160
    panel.get_by_role("button", name="Close annotations").press("Enter")
    expect(panel).to_be_hidden()
    expect(toggle).to_be_focused()
    status.press("Enter")
    expect(page.get_by_role("spinbutton", name="PDF page number")).to_be_focused()
    page.close()


def check_reader_recovery(browser, url):
    page = browser.new_page(viewport={"width": 640, "height": 480})
    page.add_init_script(FIXTURE + """
      (() => {
        const invoke = window.__TAURI_INTERNALS__.invoke;
        const failures = ['Temporary read error', 'Invalid input: The PDF is unavailable on this device.'];
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          if (name === 'open_reader_pdf' && !args.preview && failures.length) throw failures.shift();
          if (name === 'plugin:dialog|open') return '/tmp/recovered.pdf';
          if (name === 'locate_pdf') { window.relinkedPdf = args; return null; }
          return invoke(name, args);
        };
      })();
    """)
    page.goto(url)
    page.locator(".paper-row.selected").press("Control+Enter")
    expect(page.get_by_text("Temporary read error", exact=True)).to_be_visible()
    retry = page.get_by_role("button", name="Retry", exact=True)
    expect(retry).to_be_focused()
    expect(page.get_by_role("button", name="Locate PDF", exact=True)).to_have_count(0)
    retry.press("Enter")
    locate = page.get_by_role("button", name="Locate PDF", exact=True)
    expect(locate).to_be_visible()
    locate.press("Enter")
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-document", "pdf")
    assert page.evaluate("window.relinkedPdf") == {"attachment": "pdf", "path": "/tmp/recovered.pdf"}
    expect(page.get_by_role("main", name="PDF reading area")).to_be_focused()
    page.close()


def check_annotation_panel_on_page_turn(browser, url):
    two_pages = pdf(0, ("0.03 0.74 0.28",))
    reply = list(len(two_pages).to_bytes(8, "little") + bytes(4) + two_pages)
    page = browser.new_page(viewport={"width": 640, "height": 480})
    page.add_init_script(FIXTURE.replace(str(PDF_REPLY), str(reply)) + """
      (() => {
        localStorage.setItem('prometheia.desktop.annotations-open.compact', 'true');
        const invoke = window.__TAURI_INTERNALS__.invoke;
        window.__TAURI_INTERNALS__.invoke = async (name, args) => {
          const result = await invoke(name, args);
          if (name === 'library_snapshot') {
            const item = result.references[0];
            const [highlight] = item.annotations;
            item.annotations = Array.from({length: 100}, (_, index) =>
              ({...highlight, id: 'item-' + index, text: 'Annotation ' + index}));
          }
          return result;
        };
      })();
    """)
    page.goto(url)
    page.locator(".paper-row.selected").press("Control+Enter")
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    ready = page.locator('.pdf-page[data-active-page][data-painted="true"]')
    expect(ready).to_have_attribute("data-page", "1")
    panel = page.locator("#reader-annotations")
    original = panel.element_handle()
    first = panel.get_by_role("button", name="Edit highlight").first.element_handle()
    panel.evaluate("panel => { panel.scrollTop = 500; }")
    expect(panel).to_be_visible()
    page.get_by_role("button", name="Next page").press("Enter")
    expect(ready).to_have_attribute("data-page", "2")
    assert original.evaluate("panel => panel.isConnected && panel.scrollTop === 500")
    assert first.evaluate("control => control.isConnected")
    page.close()


def check_github_repository(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 780})
    page.add_init_script(FIXTURE + """
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'reference_github_repository') {
          return args.reference === 'ref' ? 'https://github.com/lab/optics' : null;
        }
        if (name === 'open_github_repository') {
          window.openedRepository = args.url;
          return null;
        }
        return invoke(name, args);
      };
    """)
    page.goto(url)
    publication = page.get_by_role("complementary", name="Reference details")
    github = publication.get_by_role("button", name="Open GitHub repository")
    expect(github).to_be_visible()
    github.press("Enter")
    assert page.evaluate("window.openedRepository") == "https://github.com/lab/optics"
    page.close()


def check_duplicate_capture(browser, url):
    page = browser.new_page(viewport={"width": 1024, "height": 660})
    page.add_init_script(FIXTURE + """
      localStorage.setItem('fixture.reader.intent', JSON.stringify({type:'capture', source:{
        title:'Calibration study', doi:'10.1234/qa.calibration', url:'https://example.org/study',
      }}));
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (name,args) => {
        const data = await invoke(name,args);
        if (name === 'library_snapshot') data.references[0].fields.DOI = '10.1234/qa.calibration';
        return data;
      };
    """)
    page.goto(url)
    dialog = page.get_by_role("dialog", name="Capture from browser")
    expect(dialog.get_by_role("button", name="Open existing reference")).to_be_visible()
    expect(dialog.get_by_role("button", name="Attach PDF to existing")).to_be_visible()
    expect(dialog.get_by_role("button", name="Save to library", include_hidden=True)).to_be_hidden()
    title = dialog.get_by_label("Title", exact=True)
    expect(title).to_be_hidden()
    dialog.get_by_text("Review details", exact=True).click()
    expect(title).to_be_visible()
    dialog.get_by_label("DOI", exact=True).fill("10.1234/another.paper")
    expect(dialog.get_by_role("button", name="Save to library")).to_be_enabled()
    page.close()


def check_queued_captures(browser, url):
    page = browser.new_page(viewport={"width": 1360, "height": 900})
    page.add_init_script(FIXTURE + """
      const callbacks = [];
      const nativeQueue = [];
      const { invoke } = window.__TAURI_INTERNALS__;
      window.__TAURI_INTERNALS__.transformCallback = callback => callbacks.push(callback);
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'plugin:event|listen' && args.event === 'desktop-intent-ready') {
          window.issueDesktopIntent = intent => {
            nativeQueue.push(intent);
            callbacks[args.handler - 1]({ event: args.event });
          };
          return 1;
        }
        if (name === 'take_startup_intent') return nativeQueue.shift() ?? null;
        return invoke(name, args);
      };
    """)
    page.goto(url)
    page.wait_for_function("typeof window.issueDesktopIntent === 'function'")
    page.get_by_role("button", name="Add note", exact=True).click()
    note = page.get_by_role("dialog", name="Add note")
    note.get_by_label("Title", exact=True).fill("Unsaved observation")
    note.get_by_label("Note", exact=True).fill("This text must survive an incoming capture.")
    page.evaluate("""() => {
      for (const title of ['First incoming paper', 'Second incoming paper']) {
        window.issueDesktopIntent({ type: 'capture', source: { title, url: 'https://example.com/paper' } });
      }
      window.issueDesktopIntent({ type: 'open', source: { attachment: 'appendix', page: 2 } });
    }""")
    expect(note.get_by_label("Title", exact=True)).to_have_value("Unsaved observation")
    expect(note.get_by_label("Note", exact=True)).to_have_value("This text must survive an incoming capture.")
    note.get_by_role("button", name="Add note", exact=True).click()

    capture = page.get_by_role("dialog", name="Capture from browser")
    title = capture.get_by_label("Title", exact=True)
    expect(title).to_have_value("First incoming paper")
    title.press("Escape")
    expect(title).to_have_value("Second incoming paper")
    title.press("Escape")
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
    page.close()


def check_stale_pdf_hit(browser, url, return_to_original_page=False):
    page = browser.new_page(viewport={"width": 1360, "height": 900})
    page.add_init_script(FIXTURE + """
      const { invoke } = window.__TAURI_INTERNALS__;
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'research_action' && args.action.type === 'searchPdfPage') {
          return { hits: [{ attachment: 'appendix', page: 1, title: 'Calibration study',
            excerpt: 'Prometheia benchmark fixture', paperPosition: 1 }], hasMore: false };
        }
        return invoke(name, args);
      };
      const send = Worker.prototype.postMessage;
      const delayed = [];
      let delayText = true;
      let pendingStreams = 0;
      const streamClose = 3;
      Worker.prototype.postMessage = function(message, ...extra) {
        if (delayText && message.action === 'GetTextContent' && message.data.pageIndex === 0) {
          const worker = this;
          // Wait for this PDF.js text stream to close, then allow its consumers to paint.
          const onMessage = ({ data }) => {
            if (data.streamId !== message.streamId || data.stream !== streamClose) return;
            worker.removeEventListener('message', onMessage);
            if (--pendingStreams === 0) {
              requestAnimationFrame(() => requestAnimationFrame(() => { window.sourceTextFinished = true; }));
            }
          };
          pendingStreams++;
          delayed.push(() => {
            worker.addEventListener('message', onMessage);
            send.call(worker, message, ...extra);
          });
          window.releaseSourceText = () => {
            delayText = false;
            delayed.forEach(release => release());
          };
          return;
        }
        return send.call(this, message, ...extra);
      };
    """)
    page.goto(url)
    page.locator("#desktop-query").fill("fixture")
    page.get_by_role("button", name="View all pages", exact=True).click()
    hit = page.locator('[data-desktop="open-pdf-hit"]')
    hit.click()
    page.wait_for_function("typeof window.finishPdf === 'function'")
    page.evaluate("window.finishPdf()")
    page.wait_for_function("typeof window.releaseSourceText === 'function'")
    page.get_by_role("button", name="Next page", exact=True).click()
    painted = page.locator('.pdf-page[data-active-page][data-painted="true"]')
    expect(painted).to_have_attribute("data-page", "2")
    if return_to_original_page:
        page.get_by_role("button", name="Previous page", exact=True).click()
    page.evaluate("window.releaseSourceText()")
    page.wait_for_function("window.sourceTextFinished === true")
    expect(painted).to_have_attribute("data-page", "1" if return_to_original_page else "2")
    expect(page.locator(".pdf-search-hit")).to_have_count(0)
    page.get_by_role("button", name="Back to search", exact=True).click()
    hit.click()
    expect(painted).to_have_attribute("data-page", "1")
    expect(page.locator(".pdf-search-hit.current")).to_be_visible()
    page.close()


def check_capture_recovery(browser, url, width, height):
    page = browser.new_page(viewport={"width": width, "height": height})
    page.add_init_script(FIXTURE + """
      localStorage.setItem('fixture.reader.intent', JSON.stringify({type: 'capture', source: {
        title:'Optical Calibration Protocol', authors:['Leila Martin','Devon Lee'],
        doi:'10.1234/qa.calibration', date:'2025-11-12', journal:'Desktop Connector Fixture',
        volume:'12', issue:'3', pages:'51–59', url:'https://example.com/paper',
        pdfUrl:'https://example.com/available-in-browser.pdf',
      }}));
      window.captureRequests = [];
      window.localPdf = null;
      const invoke = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (name, args) => {
        if (name === 'plugin:dialog|open') return window.localPdf;
        if (name === 'research_action' && args.action.type === 'capture') {
          window.captureRequests.push(args.action);
          if (args.action.download) throw 'The linked PDF is unavailable to Prometheia.';
          return 'ref';
        }
        return invoke(name, args);
      };
    """)
    page.goto(url)
    dialog = page.get_by_role("dialog", name="Capture from browser")
    save = dialog.get_by_role("button", name="Save to library")
    expect(save).to_be_in_viewport(ratio=1)
    title = dialog.get_by_label("Title", exact=True)
    title.fill("Reviewed calibration protocol")
    dialog.get_by_label("Folder").select_option("calibration")
    expect(dialog.get_by_label("Download the linked PDF")).to_be_checked()
    expect(dialog.get_by_label("Check citation counts on capture")).to_be_checked()
    expect(save).to_be_in_viewport(ratio=1)
    save.press("Enter")
    alert = dialog.get_by_role("alert")
    expect(alert).to_have_text("The linked PDF is unavailable to Prometheia.")
    expect(save).to_be_in_viewport(ratio=1)
    choose = dialog.get_by_role("button", name="Choose local PDF")
    choose.click()
    expect(alert).to_be_visible()
    page.evaluate("window.localPdf = '/tmp/local-copy.pdf'")
    choose.click()
    expect(alert).to_have_count(0)
    expect(save).to_be_focused()
    expect(save).to_be_in_viewport(ratio=1)
    expect(dialog.get_by_text("local-copy.pdf", exact=True)).to_be_in_viewport()
    expect(title).to_have_value("Reviewed calibration protocol")
    expect(dialog.get_by_label("Volume")).to_have_value("12")
    expect(dialog.get_by_label("Folder")).to_have_value("calibration")
    assert dialog.evaluate("d => d.scrollHeight === d.clientHeight && d.scrollTop === 0")
    save.press("Enter")
    expect(dialog).to_be_hidden()
    failed, recovered = page.evaluate("window.captureRequests")
    assert failed["download"] == "https://example.com/available-in-browser.pdf"
    assert recovered["download"] is None
    assert recovered["source"]["pdf"] == "/tmp/local-copy.pdf"
    assert recovered["source"]["collection"] == "calibration"
    page.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dist", type=Path, help="directory produced by npm run build")
    args = parser.parse_args()
    with sync_playwright() as pw, serve(args.dist.resolve(strict=True)) as url:
        browser = pw.chromium.launch(args=["--disable-overlay-scrollbar"], ignore_default_args=["--hide-scrollbars"])
        for width in (1240, 720):
            check_library_scrollbars(browser, url, width)
            print(f"Independent Library scrollbars passed at {width}px")
        for width, height in ((984, 658), (760, 520), (640, 480), (1360, 780)):
            check_compact_reader(browser, url, width, height)
            print(f"Reader with visible scrollbars passed at {width}×{height}px")
        check_reader_breakpoint(browser, url)
        check_reader_recovery(browser, url)
        check_annotation_panel_on_page_turn(browser, url)
        check_continuous_reader(browser, url)
        print("120-page continuous reader passed lazy rendering, scrolling and page jumps")
        print("PDF retry, file recovery, and annotation panel retention passed")
        browser.close()
        browser = pw.chromium.launch()
        check_appearance(browser, url)
        print("Appearance passed system changes, focus retention, Dark and Sepia persistence, and PDF colors")
        check_agent_project_proposal(browser, url)
        check_agent_pdf_refresh(browser, url)
        print("Agent permissions and project proposal review passed")
        check_safe_filing(browser, url)
        print("Safe filing and move undo passed")
        check_project_management(browser, url)
        print("Projects passed create, rename, cancel deletion, and delete")
        for width, height in ((1024, 718), (390, 480)):
            check_group_map(browser, url, width, height)
            print(f"Research group map passed at {width}×{height}px")
        for width in (1360, 640):
            check_sidebar_and_shortcuts(browser, url, width)
            check_unified_library_search(browser, url, width)
            print(f"Unified library and PDF search, scope, and Inbox badge passed at {width}px")
            print(f"Pinned sidebar and keyboard shortcuts passed at {width}px")
            check_full_group_map(browser, url, width)
            print(f"Full map, wheel zoom, pan and List passed at {width}px")
            check_dense_group_map(browser, url, width)
            print(f"Dense canvas map, paging, zoom and search passed at {width}px")
            check_paper_citation_map(browser, url, width)
            print(f"Paper citation map and source-page links passed at {width}px")
            check_stats_workspace(browser, url, width)
            print(f"Library stats and Research map passed at {width}px")
        check_library_pdf_preview(browser, url)
        print("Library PDF previews passed selection, cancellation, caching, and navigation checks")
        check_continue_reading_preview(browser, url)
        print("Continue reading previews passed the saved page, fallback, and shared thumbnail checks")
        check_compact_library(browser, url)
        check_desktop_inspector_preference(browser, url)
        check_adjustable_sidebars(browser, url)
        print("Sidebar resizing, keyboard sizing, persisted widths and compact layout passed")
        print("Automatic desktop inspector and consolidated actions passed")
        print("Compact library passed visible rows, partial attachments, and details drawer keyboard navigation")
        check_persistent_citation_key(browser, url)
        print("Saved citation keys passed collision checking, reload, copy, export, and linked BibTeX")
        check_library_double_click(browser, url)
        print("Double-click opened a local PDF and reported an unavailable PDF")
        check_citation_refresh(browser, url)
        print("Cached citation count and retraction remain visible through a failed refresh")
        for width, height in ((1024, 718), (390, 480)):
            check_related_map(browser, url, width, height)
            print(f"Related paper map passed at {width}×{height}px")
            check_citing_dialog(browser, url, width, height)
            print(f"Citing dialog passed at {width}×{height}px")
        check_duplicate_capture(browser, url)
        check_queued_captures(browser, url)
        check_stale_pdf_hit(browser, url)
        check_stale_pdf_hit(browser, url, return_to_original_page=True)
        print("Queued captures preserve drafts and late search results preserve the current PDF page")
        for width, height in ((1024, 660), (640, 480)):
            check_capture_recovery(browser, url, width, height)
            print(f"Capture recovery passed at {width}×{height}px")
        for width in (1360, 620):
            command = "Control" if width == 1360 else "Meta"
            page = browser.new_page(viewport={"width":width, "height": 900}, locale="en-US")
            page.add_init_script(FIXTURE)
            page.goto(url)
            title = page.get_by_text("Calibration study", exact=True).first
            expect(title).to_be_visible()
            star = page.get_by_role("button", name="Star reference")
            if star.is_visible():
                snapshots = page.evaluate("window.snapshotCalls")
                star.focus()
                page.keyboard.press("Enter")
                expect(star).to_have_attribute("aria-pressed", "true")
                expect(star).to_be_focused()
                assert page.evaluate("window.snapshotCalls") == snapshots

            # Keep a caret and selection intact when a new note refreshes the workspace.
            search = page.locator("#desktop-query")
            search.fill("no matching phrase")
            expect(page.locator(".paper-row")).to_have_count(0)
            search.fill("Ada Lovelace")
            expect(page.locator(".paper-row")).to_have_count(1)
            search.fill("optical protocol")
            expect(page.locator(".paper-row")).to_have_count(1)
            search.fill("Calibration")
            search.evaluate("(field) => field.setSelectionRange(2, 5)")
            page.evaluate("window.oldQuery = document.activeElement; window.refreshWithAgentNote()")
            page.wait_for_function("document.activeElement?.id === 'desktop-query' && document.activeElement !== window.oldQuery && document.activeElement.selectionStart === 2")
            expect(search).to_be_focused()
            assert search.evaluate("field => [field.selectionStart, field.selectionEnd]") == [2, 5]

            # Force the opener to be replaced while the modal is open.
            if star.is_visible():
                page.evaluate("window.delayStar()")
                star.focus()
                page.keyboard.press("Enter")
                page.wait_for_function("typeof window.finishStar === 'function'")
            settings = page.get_by_role("button", name="Settings", exact=True)
            settings.press("Enter")
            dialog = page.get_by_role("dialog")
            dialog.get_by_role("button", name="Agent access").press("Enter")
            expect(dialog).to_be_visible()
            for _ in range(12):
                page.keyboard.press("Tab")
                assert page.evaluate("document.querySelector('dialog').contains(document.activeElement) || document.activeElement === document.body")
            if star.is_visible():
                page.evaluate("window.finishStar()")
                # The modal makes the background inert, but an attribute locator can observe the update.
                expect(page.locator('[data-desktop="star"]')).to_have_attribute("aria-pressed", "false")
            page.keyboard.press("Escape")
            expect(dialog).to_be_hidden()
            expect(settings).to_be_focused()

            if star.is_visible():
                # A snapshot requested before the star write must not overwrite it.
                snapshots = page.evaluate("window.snapshotCalls")
                page.evaluate("window.delaySnapshot(); window.refreshWithAgentNote()")
                page.wait_for_function("typeof window.finishSnapshot === 'function'")
                star.click()
                expect(star).to_have_attribute("aria-pressed", "true")
                page.evaluate("window.finishSnapshot()")
                page.wait_for_function("count => window.snapshotCalls === count", arg=snapshots + 2)
                expect(star).to_have_attribute("aria-pressed", "true")

                views = page.get_by_role("combobox", name="Library views")
                page.get_by_role("button", name="Starred", exact=True).click()
                expect(page.locator(".paper-row")).to_have_count(1)
                star.focus()
                page.keyboard.press("Enter")
                expect(page.locator(".paper-row")).to_have_count(0)
                expect(search).to_be_focused()
                if views.is_visible():
                    views.select_option("library")
                else:
                    page.get_by_role("button", name="Library", exact=True).click()

            settings.press("Enter")
            dialog.get_by_role("button", name="Sync & backup").press("Enter")
            expect(dialog).to_be_visible()
            go = dialog.get_by_role("button", name="Sync now")
            go.focus()
            page.keyboard.press("Enter")
            expect(dialog.get_by_text("Syncing library…", exact=True)).to_be_visible()
            expect(dialog.get_by_role("heading", name="Library sync")).to_be_focused()
            page.evaluate("window.finishSync()")
            expect(go).to_be_enabled()
            expect(dialog.get_by_role("heading", name="Library sync")).to_be_focused()
            page.keyboard.press("Tab")
            assert page.evaluate("document.querySelector('dialog').contains(document.activeElement)")
            page.keyboard.press("Escape")
            expect(settings).to_be_focused()
            search.fill("Calibration")
            row = page.locator('.paper-row.selected')
            row.focus()
            page.keyboard.press(f"{command}+k")
            expect(search).to_be_focused()
            row.focus()
            page.keyboard.press(f"{command}+Enter")
            expect(page.get_by_role("button", name="Library", exact=True)).to_be_focused()
            page.wait_for_function("typeof window.finishPdf === 'function'")
            cite = page.get_by_role("button", name="Cite this reference")
            cite.focus()
            page.evaluate("window.finishPdf()")
            expect(page.get_by_text("Page 1 of 1", exact=True)).to_be_visible(timeout=12000)
            expect(cite).to_be_focused()
            expect(page.locator(".pdf-text-layer span").first).to_be_attached()
            page.evaluate("window.originalCanvas = document.querySelector('.pdf-page[data-active-page] canvas')")
            page.keyboard.press(f"{command}+f")
            reader_search = page.locator("#pdf-query")
            expect(reader_search).to_be_focused()
            reader_search.evaluate("field => { window.findField = field; }")
            reader_search.fill("fixture")
            expect(page.locator(".pdf-search-hit.current").first).to_be_visible()
            page.evaluate("window.originalMark = document.querySelector('.pdf-search-hit.current')")
            page.keyboard.press("Enter")
            expect(reader_search).to_be_focused()
            assert page.evaluate("window.originalMark === document.querySelector('.pdf-search-hit.current')")
            page.keyboard.press("Escape")
            expect(reader_search).to_be_hidden()
            expect(page.locator(".pdf-search-hit")).to_have_count(0)
            expect(page.get_by_role("button", name="Find in PDF")).to_be_focused()
            page.keyboard.press(f"{command}+f")
            reader_search.fill("fixture")
            expect(page.locator(".pdf-search-hit.current").first).to_be_visible()
            assert page.evaluate("window.findField === document.querySelector('#pdf-query')")
            assert page.evaluate("window.originalCanvas === document.querySelector('.pdf-page[data-active-page] canvas')")
            rotate = page.get_by_role("button", name="Rotate PDF clockwise")
            layer = page.locator('.pdf-page[data-active-page][data-painted="true"] .pdf-text-layer')
            selectors = (".pdf-search-hit.current", ".pdf-highlight")
            unrotated = [page.evaluate(MARK_BOX, selector) for selector in selectors]
            rotate.press("Enter")
            expect(layer).to_have_attribute("data-main-rotation", "90")
            expect(rotate).to_be_focused()
            assert page.evaluate("window.findField === document.querySelector('#pdf-query')")
            assert page.locator(".pdf-page[data-active-page]").evaluate("page => page.offsetWidth > page.offsetHeight")
            for selector, (left, top, right, bottom) in zip(selectors, unrotated):
                box = page.evaluate(MARK_BOX, selector)
                expected = (1 - bottom, left, 1 - top, right)
                assert all(abs(found - target) < .02 for found, target in zip(box, expected)), (box, expected)
            for angle in (180, 270, 0):
                rotate.press("Enter")
                expect(layer).to_have_attribute("data-main-rotation", str(angle))
            page.evaluate("window.originalCanvas = document.querySelector('.pdf-page[data-active-page] canvas')")

            snapshots = page.evaluate("window.snapshotCalls")
            panel = page.locator("#reader-annotations")
            if not panel.is_visible():
                page.get_by_role("button", name="Annotations and notes").press("Enter")
            note = page.get_by_role("button", name="Add note", exact=True)
            note.click()
            dialog.get_by_label("Title").fill("Observation")
            page.keyboard.press(f"{command}+k")
            expect(dialog).to_be_visible()
            expect(dialog.get_by_label("Title")).to_be_focused()
            dialog.locator('textarea[name="text"]').fill("Saved on this page.")
            dialog.get_by_role("button", name="Add note", exact=True).click()
            expect(panel.get_by_text("Saved on this page.", exact=True)).to_be_visible()
            expect(note).to_be_focused()
            page.get_by_role("button", name="Edit note: Observation").click()
            expect(dialog.get_by_role("heading", name="Edit note", exact=True)).to_be_visible()
            dialog.locator('textarea[name="text"]').fill("Revised observation.")
            dialog.get_by_role("button", name="Save changes").click()
            expect(panel.get_by_text("Revised observation.", exact=True)).to_be_visible()
            page.get_by_role("button", name="Edit note: Observation").click()
            dialog.get_by_role("button", name="Delete", exact=True).click()
            expect(dialog).to_be_hidden()
            expect(page.locator(".reader-notes").get_by_text("Revised observation.", exact=True)).to_have_count(0)
            undo = page.get_by_role("button", name="Undo note deletion")
            expect(dialog).to_be_hidden()
            expect(undo).to_be_visible()
            undo.focus()
            expect(undo).to_be_focused()
            undo.press("Enter")
            expect(panel.get_by_text("Revised observation.", exact=True)).to_be_visible()
            expect(page.get_by_role("button", name="Edit note: Observation")).to_be_focused()
            page.get_by_role("button", name="Edit highlight", exact=True).click()
            dialog.locator('textarea[name="text"]').fill("Revised highlight")
            dialog.get_by_role("button", name="Save changes").click()
            expect(page.locator(".pdf-highlight")).to_have_attribute("title", "Revised highlight")
            page.get_by_role("button", name="Edit highlight", exact=True).click()
            dialog.get_by_role("button", name="Delete", exact=True).click()
            expect(page.locator(".pdf-highlight")).to_have_count(0)
            undo = page.get_by_role("button", name="Undo highlight deletion")
            expect(dialog).to_be_hidden()
            expect(undo).to_be_visible()
            undo.focus()
            expect(undo).to_be_focused()
            undo.press("Enter")
            expect(page.locator(".pdf-highlight")).to_have_attribute("title", "Revised highlight")
            page.get_by_role("button", name="Highlight current match").press("Enter")
            expect(dialog.locator('textarea[name="text"]')).to_have_value("fixture")
            dialog.get_by_role("button", name="Close dialog").press("Enter")
            expect(page.locator(".pdf-search-hit.current").first).to_be_visible()
            assert page.evaluate("window.originalCanvas === document.querySelector('.pdf-page[data-active-page] canvas')")
            assert page.evaluate("window.snapshotCalls") == snapshots

            page.keyboard.press(f"{command}+k")
            expect(search).to_be_focused()
            expect(search).to_have_value("Calibration")
            assert search.evaluate("field => [field.selectionStart, field.selectionEnd]") == [0, 11]
            main_tab = page.get_by_role("button", name="calibration.pdf", exact=True)
            expect(main_tab).to_be_visible()
            details = page.get_by_role("complementary", name="Reference details")
            if not details.is_visible():
                page.locator(".paper-row[data-active-row]").click()
            page.get_by_role("button", name="Method appendix", exact=True).click()
            page.wait_for_function("window.pdfLoads.length === 2")
            page.evaluate("window.finishPdf()")
            status = page.locator(".reader-page-status")
            expect(status).to_have_text("Page 1 of 2")
            status.focus()
            page.keyboard.press("Enter")
            page_number = page.get_by_role("spinbutton", name="PDF page number")
            expect(page_number).to_be_focused()
            page_number.fill("3")
            page_number.press("Enter")
            expect(page_number).to_be_focused()
            expect(status).to_have_text("Page 1 of 2")
            page_number.fill("2")
            page_number.press("Enter")
            expect(status).to_have_text("Page 2 of 2")
            expect(status).to_be_focused()
            expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
            status.press("Enter")
            page_number.press("Escape")
            expect(status).to_be_focused()
            expect(page_number).to_be_hidden()
            area = page.get_by_role("main", name="PDF reading area")
            zoom = page.get_by_role("combobox", name="PDF zoom")
            area.press(f"{command}+0")
            expect(zoom).to_have_value("1")
            area.press(f"{command}+Equal")
            expect(zoom).to_have_value("1.25")
            area.press(f"{command}+Minus")
            expect(zoom).to_have_value("1")
            expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
            area.press("ArrowLeft")
            expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "1")
            area.press("ArrowRight")
            expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
            if width == 1360:
                page.mouse.move(600, 550)
                page.keyboard.down("Control")
                page.mouse.wheel(0, -180)
                page.keyboard.up("Control")
                expect(zoom).to_have_value("1.25")
                area.press("Control+0")
                expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
                area.evaluate("stage => stage.scrollTop = 0")
                expect(status).to_have_text("Page 1 of 2")
                page.mouse.wheel(0, area.evaluate("stage => stage.querySelector('[data-page=\"2\"]').offsetTop + 40"))
                expect(status).to_have_text("Page 2 of 2")
                expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
                assert page.locator(".pdf-page canvas").count() <= 2
            for label in ("Zoom in", "Zoom in"):
                page.get_by_role("button", name=label, exact=True).click()
                expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
            area.press("Home")
            drawn = page.locator('.pdf-page[data-active-page][data-painted="true"]')
            expect(drawn).to_have_attribute("data-page", "1")
            expect(area).to_be_focused()
            current_canvas = drawn.locator("canvas").element_handle()
            area.press("PageDown")
            page.wait_for_function("document.querySelector('.reader-stage').scrollTop > 0")
            assert current_canvas.evaluate("el => el.isConnected")
            for _ in range(5):
                area.press("PageDown")
            expect(drawn).to_have_attribute("data-page", "2")
            expect(area).to_be_focused()
            area.press("Home")
            expect(drawn).to_have_attribute("data-page", "1")
            assert page.evaluate("document.querySelector('.reader-stage').scrollTop") == 0
            area.press("Space")
            page.wait_for_function("document.querySelector('.reader-stage').scrollTop > 0")
            area.press("Shift+Space")
            expect(drawn).to_have_attribute("data-page", "1")
            area.press("End")
            expect(drawn).to_have_attribute("data-page", "2")
            assert page.evaluate(READING_POINT)["y"] > .98
            expect(area).to_be_focused()
            page.evaluate("""() => {
                const stage = document.querySelector('.reader-stage');
                const page = document.querySelector('.pdf-page[data-active-page]');
                stage.scrollLeft = (stage.scrollWidth - stage.clientWidth) / 2;
                stage.scrollTop = page.offsetTop - parseFloat(getComputedStyle(stage).paddingTop)
                    + (page.offsetHeight - stage.clientHeight + 2 * parseFloat(getComputedStyle(stage).paddingTop)) * 0.6;
            }""")
            page.wait_for_function("""() => {
                const saved = JSON.parse(localStorage.getItem('prometheia.reader.appendix'));
                return saved?.scroll?.x > 0.45 && saved.scroll.y > 0.55;
            }""")
            reading_point = page.evaluate(READING_POINT)
            appendix_tab = page.get_by_role("button", name="appendix.pdf", exact=True)
            expect(appendix_tab).to_have_attribute("aria-pressed", "true")
            page.keyboard.press(f"{command}+1")
            expect(main_tab).to_be_focused()
            expect(main_tab).to_have_attribute("aria-pressed", "true")
            expect(reader_search).to_have_value("fixture")
            page.keyboard.press("Control+Tab")
            expect(appendix_tab).to_be_focused()
            expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
            assert all(abs(page.evaluate(READING_POINT)[axis] - reading_point[axis]) < 0.02 for axis in ("x", "y"))
            page.keyboard.press(f"{command}+1")
            expect(main_tab).to_be_focused()
            page.keyboard.press(f"{command}+9")
            expect(appendix_tab).to_be_focused()
            page.keyboard.press("Delete")
            expect(appendix_tab).to_have_count(0)
            expect(main_tab).to_be_focused()
            assert page.evaluate("window.pdfLoads") == ["pdf", "appendix"]
            page.keyboard.press("Delete")
            expect(search).to_be_focused()
            expect(main_tab).to_have_count(0)
            assert page.evaluate("JSON.parse(localStorage.getItem('prometheia.desktop.open-pdfs'))") == {
                "tabs": [], "active": None,
            }
            page.evaluate("""() => localStorage.setItem('prometheia.desktop.open-pdfs',
                JSON.stringify({tabs:['appendix'], active:'appendix'}))""")
            page.reload()
            page.wait_for_function("typeof window.finishPdf === 'function'")
            page.evaluate("window.finishPdf()")
            expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
            zoom = page.get_by_role("combobox", name="PDF zoom")
            expect(zoom).to_have_value("1.5")
            assert all(abs(page.evaluate(READING_POINT)[axis] - reading_point[axis]) < 0.02 for axis in ("x", "y"))
            page.evaluate("""() => localStorage.setItem('fixture.reader.intent', JSON.stringify({
                type: 'open', source: {attachment:'appendix', page:2}
            }))""")
            page.reload()
            page.wait_for_function("typeof window.finishPdf === 'function'")
            page.evaluate("window.finishPdf()")
            expect(page.locator('.pdf-page[data-active-page][data-painted="true"]')).to_have_attribute("data-page", "2")
            assert page.evaluate("document.querySelector('.reader-stage').scrollTop") >= 0
            assert page.evaluate("document.querySelector('.reader-stage').scrollLeft") == 0
            assert page.evaluate("scrollY") == 0

            painted = page.locator('.pdf-page[data-active-page][data-painted="true"]')
            zoom.select_option("width")
            expect(zoom).to_be_focused()
            expect(painted).to_be_visible()
            assert painted.evaluate("""page => {
                const stage = page.parentElement;
                const padding = getComputedStyle(stage);
                return Math.abs(page.offsetWidth - (stage.clientWidth -
                    parseFloat(padding.paddingLeft) - parseFloat(padding.paddingRight))) <= 1;
            }""")

            zoom.select_option("page")
            expect(painted).to_be_visible()
            page.get_by_role("button", name="Find in PDF").click()
            reader_search.fill("fixture")
            expect(page.locator(".pdf-search-hit.current").first).to_be_visible()
            old_page = painted.element_handle()
            field = reader_search.element_handle()
            reader_search.evaluate("el => el.setSelectionRange(0,4)")
            page.set_viewport_size({"width": width, "height": 720})
            page.wait_for_function("previous => !previous.isConnected", arg=old_page)
            expect(painted).to_be_visible()
            expect(reader_search).to_be_focused()
            assert field.evaluate("el => el === document.querySelector('#pdf-query') && el.selectionEnd === 4")
            expect(page.locator(".pdf-search-hit.current").first).to_be_visible()
            assert painted.evaluate("""page => {
                const stage = page.parentElement;
                const bottom = innerWidth <= 680 ? innerHeight : stage.getBoundingClientRect().bottom;
                return page.getBoundingClientRect().bottom <= bottom + 1;
            }""")

            page.reload()
            page.wait_for_function("typeof window.finishPdf === 'function'")
            page.evaluate("window.finishPdf()")
            expect(painted).to_be_visible()
            expect(zoom).to_have_value("page")

            # A lower-right source rect is hidden vertically and horizontally at 150%.
            page.evaluate("""() => {
                localStorage.setItem('prometheia.reader.appendix', JSON.stringify({page:2, zoom:1.5}));
                localStorage.setItem('fixture.reader.intent', JSON.stringify({
                    type: 'open', source: {attachment:'appendix', page:2, rects:'[[550,35,590,77]]'}
                }));
            }""")
            page.reload()
            page.wait_for_function("typeof window.finishPdf === 'function'")
            page.evaluate("window.finishPdf()")
            expect(painted).to_have_attribute("data-page", "2")
            expect(page.locator(".pdf-passage-target")).to_have_count(1)
            assert page.evaluate(PASSAGE_IN_VIEW, ".pdf-passage-target")

            # Page-level links start at the top. Find then reveals the footer without closing its toolbar.
            page.evaluate("""() => localStorage.setItem('fixture.reader.intent', JSON.stringify({
                type: 'open', source: {attachment:'appendix', page:2}
            }))""")
            page.reload()
            page.wait_for_function("typeof window.finishPdf === 'function'")
            page.evaluate("window.finishPdf()")
            expect(painted).to_have_attribute("data-page", "2")
            page.get_by_role("button", name="Find in PDF").click()
            reader_search.fill("page 2")
            expect(page.locator(".pdf-search-hit.current").first).to_be_visible()
            assert page.evaluate(PASSAGE_IN_VIEW, ".pdf-search-hit.current")
            expect(reader_search).to_be_focused()
            rotate.click()
            expect(layer).to_have_attribute("data-main-rotation", "90")
            page.evaluate("""() => localStorage.setItem('fixture.reader.intent', JSON.stringify({
                type: 'open', source: {attachment:'appendix', page:2, rects:'[[550,35,590,77]]'}
            }))""")
            page.reload()
            page.wait_for_function("typeof window.finishPdf === 'function'")
            page.evaluate("window.finishPdf()")
            expect(layer).to_have_attribute("data-main-rotation", "90")
            expect(painted).to_have_attribute("data-page", "2")
            assert page.evaluate(PASSAGE_IN_VIEW, ".pdf-passage-target")
            print(f"Passed at {width}px")
            page.close()
        # View rotation composes with the PDF's own orientation.
        sideways = pdf(0, rotation=90)
        reply = list(len(sideways).to_bytes(8, "little") + bytes(4) + sideways)
        page = browser.new_page(viewport={"width": 1360, "height": 900}, locale="en-US")
        page.add_init_script(FIXTURE.replace(str(PDF_REPLY), str(reply)))
        page.goto(url)
        page.locator(".paper-row.selected").press("Control+Enter")
        page.wait_for_function("typeof window.finishPdf === 'function'")
        page.evaluate("window.finishPdf()")
        layer = page.locator('.pdf-page[data-active-page][data-painted="true"] .pdf-text-layer')
        rotate = page.get_by_role("button", name="Rotate PDF clockwise")
        expect(layer).to_have_attribute("data-main-rotation", "90")
        for angle in (180, 270, 0):
            rotate.press("Enter")
            expect(layer).to_have_attribute("data-main-rotation", str(angle))
        page.close()
        for width in (1360, 620):
            check_contents(browser, url, width)
            print(f"PDF contents passed at {width}px")
            check_doi_discovery(browser, url, width)
            print(f"DOI discovery passed at {width}px")
            check_linked_pdf_mapping(browser, url, width)
            print(f"Linked PDF folder mapping passed at {width}px")
            check_reader_attachments(browser, url, width)
            print(f"Reader attachments passed at {width}px")
            check_folder_actions(browser, url, width)
            print(f"Folder actions passed at {width}px")
            check_collection_removal(browser, url, width)
            print(f"Collection removal passed at {width}px")
            check_formatted_bibliography(browser, url, width)
            print(f"Formatted bibliography passed at {width}px")
        check_direct_selection(browser, url)
        print("Direct multi-paper selection, batch filing and contextual actions passed")
        check_context_menus(browser, url)
        print("Context menus, keyboard navigation, folder rename, PDF copy and highlight passed")
        check_arxiv_download(browser, url)
        check_arxiv_batch_download(browser, url)
        print("Batch arXiv recovery passed filtering, progress, failure continuation and stop controls")
        check_reference_deletion(browser, url)
        print("Single folder removal, confirmed library deletion and bulk deletion passed")
        check_github_repository(browser, url)
        print("GitHub repository button passed")
        print(browser.version)


if __name__ == "__main__":
    main()
