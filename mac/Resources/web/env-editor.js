// The env view's text mode (EnvTextEditor.swift, env-editor.html): the .env file in Monaco, VS Code's own editor, set up as
// VS Code's is on a Mac.
//  - Colours: VS Code 1.149's default theme, Dark 2026 (extensions/theme-defaults/themes: 2026-dark.json, which includes dark_modern.json,
//    which includes dark_plus.json, which includes dark_vs.json; the lists below are those four resolved, in that order).
//  - Colouring: VS Code's built-in dotenv grammar (extensions/dotenv/syntaxes/dotenv.tmLanguage.json), its patterns ported
//    one for one into the tokenizer below; each token carries the grammar's own scope name, so Dark 2026's scope rules pick
//    its colour.
//  - Editor: Monaco's own defaults are VS Code's (Menlo, Monaco, 'Courier New' at 12 with the line height of 1.5 on a Mac,
//    line numbers, minimap, whitespace shown in a selection, a blinking cursor, ⌘F, ⌘D, ⌥↑/↓, ⌘/ …). Only what could change a value
//    is off: auto-closing, autocomplete, links, drops, rich copies.
// The text goes to and from the app through the "envEditor" message handler, nothing else leaves the page.
(() => {
  'use strict';
  const THEME = {"colors":{"checkbox.border":"#707070","editor.background":"#121314","editor.foreground":"#BBBEBF","editorGroupHeader.connectedTabsBackground":"#202122","editorGroupHeader.tabsBorder":"#2A2B2C","editor.inactiveSelectionBackground":"#27678260","editorIndentGuide.background1":"#8384854D","editorIndentGuide.activeBackground1":"#838485","editor.selectionHighlightBackground":"#27678260","list.dropBackground":"#3994BC1A","input.placeholderForeground":"#555555","menu.background":"#202122","menu.foreground":"#bfbfbf","menu.separatorBackground":"#2A2B2C","menu.border":"#2A2B2C","menu.selectionBackground":"#3994BC26","list.activeSelectionIconForeground":"#FFF","widget.border":"#2A2B2C","badge.background":"#307E9F","badge.foreground":"#FFFFFF","button.background":"#297AA0","button.border":"#297AA0","button.foreground":"#FFFFFF","button.hoverBackground":"#2B7DA3","button.secondaryBackground":"#00000000","button.secondaryForeground":"#CCCCCC","button.secondaryHoverBackground":"#FFFFFF10","checkbox.background":"#242526","descriptionForeground":"#8C8C8C","dropdown.background":"#191A1B","dropdown.border":"#333536","dropdown.foreground":"#bfbfbf","dropdown.listBackground":"#191A1B","editor.findMatchBackground":"#27678290","editorGroup.border":"#FFFFFF17","editorGroupHeader.tabsBackground":"#191A1B","editorGutter.addedBackground":"#72C892","editorGutter.deletedBackground":"#F28772","editorGutter.modifiedBackground":"#0078D4","editorLineNumber.activeForeground":"#BBBEBF","editorLineNumber.foreground":"#858889","editorOverviewRuler.border":"#2A2B2C","editorWidget.background":"#202122","errorForeground":"#f48771","focusBorder":"#3994BCB3","foreground":"#bfbfbf","icon.foreground":"#8C8C8C","input.background":"#191A1B","input.border":"#333536","input.foreground":"#bfbfbf","inputOption.activeBackground":"#313233","inputOption.activeBorder":"#2A2B2C","peekViewEditor.background":"#191A1B","peekViewEditor.matchHighlightBackground":"#3994BC33","peekViewResult.background":"#191A1B","peekViewResult.matchHighlightBackground":"#3994BC33","progressBar.background":"#878889","quickInput.background":"#202122","quickInput.foreground":"#bfbfbf","textCodeBlock.background":"#242526","textLink.activeForeground":"#53A5CA","textLink.foreground":"#48A0C7","textPreformat.foreground":"#8C8C8C","textPreformat.background":"#262626","button.secondaryBorder":"#333536","checkbox.foreground":"#8C8C8C","inputOption.activeForeground":"#bfbfbf","inputValidation.infoBackground":"#1E3A47","inputValidation.infoBorder":"#3994BC","inputValidation.infoForeground":"#bfbfbf","inputValidation.warningBackground":"#352A05","inputValidation.warningBorder":"#B89500","inputValidation.warningForeground":"#bfbfbf","inputValidation.errorBackground":"#3A1D1D","inputValidation.errorBorder":"#BE1100","inputValidation.errorForeground":"#bfbfbf","scrollbar.shadow":"#191B1D4D","scrollbarSlider.background":"#A8A9AA85","scrollbarSlider.hoverBackground":"#A8A9AA90","scrollbarSlider.activeBackground":"#A8A9AA9C","list.activeSelectionBackground":"#FFFFFF22","list.activeSelectionForeground":"#ededed","list.inactiveSelectionBackground":"#2C2D2E","list.inactiveSelectionForeground":"#ededed","list.hoverBackground":"#FFFFFF14","list.hoverForeground":"#bfbfbf","toolbar.activeBackground":"#FFFFFF33","list.focusBackground":"#FFFFFF22","list.focusForeground":"#bfbfbf","list.focusOutline":"#3994BCB3","list.highlightForeground":"#48A0C7","list.invalidItemForeground":"#444444","list.errorForeground":"#f48771","list.warningForeground":"#e5ba7d","menubar.selectionBackground":"#242526","menubar.selectionForeground":"#bfbfbf","menu.selectionForeground":"#bfbfbf","menu.selectionBorder":"#3994BC","editor.placeholder.foreground":"#8C8C8C","editorStickyScroll.background":"#121314","editorStickyScrollHover.background":"#202122","editorStickyScroll.border":"#2A2B2C","editorCursor.foreground":"#BBBEBF","editor.selectionBackground":"#276782dd","editor.wordHighlightBackground":"#27678250","editor.wordHighlightStrongBackground":"#27678280","editor.findMatchHighlightBackground":"#27678280","editor.findMatchBorder":"#3994BC","editor.findRangeHighlightBackground":"#FFFFFF13","editor.hoverHighlightBackground":"#FFFFFF13","editor.lineHighlightBackground":"#242526","editor.rangeHighlightBackground":"#FFFFFF13","editorLink.activeForeground":"#3a94bc","editorWhitespace.foreground":"#8C8C8C4D","editorRuler.foreground":"#848484","editorCodeLens.foreground":"#8C8C8C","editorBracketMatch.background":"#3994BC55","editorBracketMatch.border":"#2A2B2C","editorWidget.border":"#2A2B2C","editorWidget.foreground":"#bfbfbf","editorSuggestWidget.background":"#202122","editorSuggestWidget.border":"#2A2B2C","editorSuggestWidget.foreground":"#bfbfbf","editorSuggestWidget.highlightForeground":"#bfbfbf","editorSuggestWidget.selectedBackground":"#FFFFFF26","editorSuggestWidget.focusOutline":"#3994BCB3","editorHoverWidget.background":"#202122","editorHoverWidget.border":"#2A2B2C","peekView.border":"#2A2B2C","peekViewResult.fileForeground":"#bfbfbf","peekViewResult.lineForeground":"#8C8C8C","peekViewResult.selectionBackground":"#3994BC26","peekViewResult.selectionForeground":"#bfbfbf","peekViewTitle.background":"#242526","peekViewTitleDescription.foreground":"#8C8C8C","peekViewTitleLabel.foreground":"#bfbfbf","editorGutter.background":"#121314","diffEditor.insertedLineBackground":"#347d3926","diffEditor.insertedTextBackground":"#57ab5a4d","diffEditor.removedLineBackground":"#c93c3726","diffEditor.removedTextBackground":"#f470674d","editorOverviewRuler.findMatchForeground":"#3a94bc99","editorOverviewRuler.modifiedForeground":"#6ab890","editorOverviewRuler.addedForeground":"#73c991","editorOverviewRuler.deletedForeground":"#f48771","editorOverviewRuler.errorForeground":"#f48771","editorOverviewRuler.warningForeground":"#e5ba7d","breadcrumb.foreground":"#8C8C8C","breadcrumb.background":"#121314","breadcrumb.focusForeground":"#bfbfbf","breadcrumb.activeSelectionForeground":"#bfbfbf","breadcrumbPicker.background":"#202122","quickInputList.focusBackground":"#297AA0","quickInputList.focusForeground":"#FFFFFF","quickInputList.focusIconForeground":"#FFFFFF","quickInputList.focusHighlightForeground":"#FFFFFF","quickInputTitle.background":"#202122","editorCommentsWidget.rangeBackground":"#488FAE26","editorCommentsWidget.rangeActiveBackground":"#488FAE46","minimapSlider.background":"#A8A9AA85","minimapSlider.hoverBackground":"#A8A9AA90","minimapSlider.activeBackground":"#A8A9AA9C"},"rules":[{"token":"meta.embedded","foreground":"D4D4D4"},{"token":"source.groovy.embedded","foreground":"D4D4D4"},{"token":"variable.legacy.builtin.python","foreground":"D4D4D4"},{"token":"emphasis","fontStyle":"italic"},{"token":"strong","fontStyle":"bold"},{"token":"header","foreground":"000080"},{"token":"comment","foreground":"8b949e"},{"token":"constant.language","foreground":"569cd6"},{"token":"constant.numeric","foreground":"b5cea8"},{"token":"variable.other.enummember","foreground":"79c0ff"},{"token":"keyword.operator.plus.exponent","foreground":"b5cea8"},{"token":"keyword.operator.minus.exponent","foreground":"b5cea8"},{"token":"constant.regexp","foreground":"646695"},{"token":"entity.name.tag","foreground":"7ee787"},{"token":"entity.name.tag.css","foreground":"d7ba7d"},{"token":"entity.name.tag.less","foreground":"d7ba7d"},{"token":"entity.other.attribute-name","foreground":"9cdcfe"},{"token":"entity.other.attribute-name.class.css","foreground":"d7ba7d"},{"token":"entity.other.attribute-name.id.css","foreground":"d7ba7d"},{"token":"entity.other.attribute-name.parent-selector.css","foreground":"d7ba7d"},{"token":"entity.other.attribute-name.parent.less","foreground":"d7ba7d"},{"token":"entity.other.attribute-name.pseudo-element.css","foreground":"d7ba7d"},{"token":"entity.other.attribute-name.scss","foreground":"d7ba7d"},{"token":"invalid","foreground":"f44747"},{"token":"markup.underline","fontStyle":"underline"},{"token":"markup.bold","foreground":"c9d1d9","fontStyle":"bold"},{"token":"markup.heading","foreground":"79c0ff","fontStyle":"bold"},{"token":"markup.italic","foreground":"c9d1d9","fontStyle":"italic"},{"token":"markup.strikethrough","fontStyle":"strikethrough"},{"token":"markup.inserted","foreground":"7ee787"},{"token":"markup.deleted","foreground":"ffa198"},{"token":"markup.changed","foreground":"ffa657"},{"token":"punctuation.definition.quote.begin.markdown","foreground":"6A9955"},{"token":"punctuation.definition.list.begin.markdown","foreground":"ffa657"},{"token":"markup.inline.raw","foreground":"79c0ff"},{"token":"punctuation.definition.tag","foreground":"808080"},{"token":"meta.preprocessor","foreground":"569cd6"},{"token":"entity.name.function.preprocessor","foreground":"569cd6"},{"token":"meta.preprocessor.string","foreground":"ce9178"},{"token":"meta.preprocessor.numeric","foreground":"b5cea8"},{"token":"meta.structure.dictionary.key.python","foreground":"9cdcfe"},{"token":"meta.diff.header","foreground":"79c0ff"},{"token":"storage","foreground":"569cd6"},{"token":"storage.type","foreground":"569cd6"},{"token":"storage.modifier","foreground":"569cd6"},{"token":"keyword.operator.noexcept","foreground":"569cd6"},{"token":"string","foreground":"a5d6ff"},{"token":"meta.embedded.assembly","foreground":"ce9178"},{"token":"string.tag","foreground":"ce9178"},{"token":"string.value","foreground":"ce9178"},{"token":"string.regexp","foreground":"a5d6ff"},{"token":"punctuation.definition.template-expression.begin","foreground":"569cd6"},{"token":"punctuation.definition.template-expression.end","foreground":"569cd6"},{"token":"punctuation.section.embedded","foreground":"ff7b72"},{"token":"meta.template.expression","foreground":"d4d4d4"},{"token":"support.type.vendored.property-name","foreground":"9cdcfe"},{"token":"support.type.property-name","foreground":"9cdcfe"},{"token":"source.coffee.embedded","foreground":"9cdcfe"},{"token":"keyword","foreground":"569cd6"},{"token":"keyword.control","foreground":"569cd6"},{"token":"keyword.operator","foreground":"d4d4d4"},{"token":"keyword.operator.new","foreground":"569cd6"},{"token":"keyword.operator.expression","foreground":"569cd6"},{"token":"keyword.operator.cast","foreground":"569cd6"},{"token":"keyword.operator.sizeof","foreground":"569cd6"},{"token":"keyword.operator.alignof","foreground":"569cd6"},{"token":"keyword.operator.typeid","foreground":"569cd6"},{"token":"keyword.operator.alignas","foreground":"569cd6"},{"token":"keyword.operator.instanceof","foreground":"569cd6"},{"token":"keyword.operator.logical.python","foreground":"569cd6"},{"token":"keyword.operator.wordlike","foreground":"569cd6"},{"token":"keyword.other.unit","foreground":"b5cea8"},{"token":"punctuation.section.embedded.begin.php","foreground":"569cd6"},{"token":"punctuation.section.embedded.end.php","foreground":"569cd6"},{"token":"support.function.git-rebase","foreground":"9cdcfe"},{"token":"constant.sha.git-rebase","foreground":"b5cea8"},{"token":"storage.modifier.import.java","foreground":"d4d4d4"},{"token":"variable.language.wildcard.java","foreground":"d4d4d4"},{"token":"storage.modifier.package.java","foreground":"d4d4d4"},{"token":"variable.language","foreground":"79c0ff"},{"token":"entity.name.function","foreground":"d2a8ff"},{"token":"support.function","foreground":"DCDCAA"},{"token":"support.constant.handlebars","foreground":"DCDCAA"},{"token":"entity.name.operator.custom-literal","foreground":"DCDCAA"},{"token":"support.class","foreground":"4EC9B0"},{"token":"support.type","foreground":"4EC9B0"},{"token":"entity.name.type","foreground":"4EC9B0"},{"token":"entity.name.namespace","foreground":"4EC9B0"},{"token":"entity.other.attribute","foreground":"4EC9B0"},{"token":"entity.name.scope-resolution","foreground":"4EC9B0"},{"token":"entity.name.class","foreground":"4EC9B0"},{"token":"storage.type.numeric.go","foreground":"4EC9B0"},{"token":"storage.type.byte.go","foreground":"4EC9B0"},{"token":"storage.type.boolean.go","foreground":"4EC9B0"},{"token":"storage.type.string.go","foreground":"4EC9B0"},{"token":"storage.type.uintptr.go","foreground":"4EC9B0"},{"token":"storage.type.error.go","foreground":"4EC9B0"},{"token":"storage.type.rune.go","foreground":"4EC9B0"},{"token":"storage.type.cs","foreground":"4EC9B0"},{"token":"storage.type.generic.cs","foreground":"4EC9B0"},{"token":"storage.type.modifier.cs","foreground":"4EC9B0"},{"token":"storage.type.variable.cs","foreground":"4EC9B0"},{"token":"storage.type.annotation.java","foreground":"4EC9B0"},{"token":"storage.type.generic.java","foreground":"4EC9B0"},{"token":"storage.type.java","foreground":"c9d1d9"},{"token":"storage.type.object.array.java","foreground":"4EC9B0"},{"token":"storage.type.primitive.array.java","foreground":"4EC9B0"},{"token":"storage.type.primitive.java","foreground":"4EC9B0"},{"token":"storage.type.token.java","foreground":"4EC9B0"},{"token":"storage.type.groovy","foreground":"4EC9B0"},{"token":"storage.type.annotation.groovy","foreground":"4EC9B0"},{"token":"storage.type.parameters.groovy","foreground":"4EC9B0"},{"token":"storage.type.generic.groovy","foreground":"4EC9B0"},{"token":"storage.type.object.array.groovy","foreground":"4EC9B0"},{"token":"storage.type.primitive.array.groovy","foreground":"4EC9B0"},{"token":"storage.type.primitive.groovy","foreground":"4EC9B0"},{"token":"meta.type.cast.expr","foreground":"4EC9B0"},{"token":"meta.type.new.expr","foreground":"4EC9B0"},{"token":"support.constant.math","foreground":"4EC9B0"},{"token":"support.constant.dom","foreground":"4EC9B0"},{"token":"support.constant.json","foreground":"4EC9B0"},{"token":"entity.other.inherited-class","foreground":"4EC9B0"},{"token":"punctuation.separator.namespace.ruby","foreground":"4EC9B0"},{"token":"keyword.operator.delete","foreground":"C586C0"},{"token":"keyword.other.using","foreground":"C586C0"},{"token":"keyword.other.directive.using","foreground":"C586C0"},{"token":"keyword.other.operator","foreground":"C586C0"},{"token":"entity.name.operator","foreground":"C586C0"},{"token":"variable","foreground":"ffa657"},{"token":"meta.definition.variable.name","foreground":"9CDCFE"},{"token":"support.variable","foreground":"79c0ff"},{"token":"entity.name.variable","foreground":"9CDCFE"},{"token":"constant.other.placeholder","foreground":"ff7b72"},{"token":"variable.other.constant","foreground":"79c0ff"},{"token":"meta.object-literal.key","foreground":"9CDCFE"},{"token":"support.constant.property-value","foreground":"CE9178"},{"token":"support.constant.font-name","foreground":"CE9178"},{"token":"support.constant.media-type","foreground":"CE9178"},{"token":"support.constant.media","foreground":"CE9178"},{"token":"constant.other.color.rgb-value","foreground":"CE9178"},{"token":"constant.other.rgb-value","foreground":"CE9178"},{"token":"support.constant.color","foreground":"CE9178"},{"token":"punctuation.definition.group.regexp","foreground":"CE9178"},{"token":"punctuation.definition.group.assertion.regexp","foreground":"CE9178"},{"token":"punctuation.definition.character-class.regexp","foreground":"CE9178"},{"token":"punctuation.character.set.begin.regexp","foreground":"CE9178"},{"token":"punctuation.character.set.end.regexp","foreground":"CE9178"},{"token":"keyword.operator.negation.regexp","foreground":"CE9178"},{"token":"support.other.parenthesis.regexp","foreground":"CE9178"},{"token":"constant.character.character-class.regexp","foreground":"d16969"},{"token":"constant.other.character-class.set.regexp","foreground":"d16969"},{"token":"constant.other.character-class.regexp","foreground":"d16969"},{"token":"constant.character.set.regexp","foreground":"d16969"},{"token":"keyword.operator.or.regexp","foreground":"DCDCAA"},{"token":"keyword.control.anchor.regexp","foreground":"DCDCAA"},{"token":"keyword.operator.quantifier.regexp","foreground":"d7ba7d"},{"token":"constant.character","foreground":"ff7b72"},{"token":"constant.other.option","foreground":"569cd6"},{"token":"constant.character.escape","foreground":"d7ba7d"},{"token":"entity.name.label","foreground":"C8C8C8"},{"token":"punctuation.definition.comment","foreground":"8b949e"},{"token":"string.comment","foreground":"8b949e"},{"token":"constant","foreground":"79c0ff"},{"token":"entity.name.constant","foreground":"c9d1d9"},{"token":"entity","foreground":"79c0ff"},{"token":"entity.name","foreground":"ffa657"},{"token":"meta.export.default","foreground":"ffa657"},{"token":"meta.definition.variable","foreground":"ffa657"},{"token":"variable.parameter.function","foreground":"c9d1d9"},{"token":"meta.jsx.children","foreground":"c9d1d9"},{"token":"meta.block","foreground":"c9d1d9"},{"token":"meta.tag.attributes","foreground":"c9d1d9"},{"token":"meta.object.member","foreground":"c9d1d9"},{"token":"meta.embedded.expression","foreground":"c9d1d9"},{"token":"support.class.component","foreground":"7ee787"},{"token":"storage.modifier.package","foreground":"c9d1d9"},{"token":"storage.modifier.import","foreground":"c9d1d9"},{"token":"support","foreground":"79c0ff"},{"token":"meta.property-name","foreground":"79c0ff"},{"token":"variable.other","foreground":"c9d1d9"},{"token":"invalid.broken","foreground":"ffa198","fontStyle":"italic"},{"token":"invalid.deprecated","foreground":"ffa198","fontStyle":"italic"},{"token":"invalid.illegal","foreground":"ffa198","fontStyle":"italic"},{"token":"invalid.unimplemented","foreground":"ffa198","fontStyle":"italic"},{"token":"carriage-return","foreground":"f0f6fc","fontStyle":"italic underline"},{"token":"message.error","foreground":"ffa198"},{"token":"source.regexp","foreground":"a5d6ff"},{"token":"string.regexp.character-class","foreground":"a5d6ff"},{"token":"support.constant","foreground":"79c0ff"},{"token":"support.type.property-name.json","foreground":"7ee787"},{"token":"meta.module-reference","foreground":"79c0ff"},{"token":"markup.quote","foreground":"7ee787"},{"token":"meta.diff.header.from-file","foreground":"ffa198"},{"token":"punctuation.definition.deleted","foreground":"ffa198"},{"token":"meta.diff.header.to-file","foreground":"7ee787"},{"token":"punctuation.definition.inserted","foreground":"7ee787"},{"token":"punctuation.definition.changed","foreground":"ffa657"},{"token":"markup.ignored","foreground":"0d1117"},{"token":"markup.untracked","foreground":"0d1117"},{"token":"meta.diff.range","foreground":"d2a8ff","fontStyle":"bold"},{"token":"meta.separator","foreground":"79c0ff","fontStyle":"bold"},{"token":"meta.output","foreground":"79c0ff"},{"token":"brackethighlighter.tag","foreground":"8b949e"},{"token":"brackethighlighter.curly","foreground":"8b949e"},{"token":"brackethighlighter.round","foreground":"8b949e"},{"token":"brackethighlighter.square","foreground":"8b949e"},{"token":"brackethighlighter.angle","foreground":"8b949e"},{"token":"brackethighlighter.quote","foreground":"8b949e"},{"token":"brackethighlighter.unmatched","foreground":"ffa198"},{"token":"constant.other.reference.link","foreground":"a5d6ff"},{"token":"string.other.link","foreground":"a5d6ff"},{"token":"token.info-token","foreground":"6796E6"},{"token":"token.warn-token","foreground":"CD9731"},{"token":"token.error-token","foreground":"F44747"},{"token":"token.debug-token","foreground":"B267E6"}]};

  // No worker comes from anywhere but the editor's own text (editor/workers.js): the page may not load one from a file.
  self.MonacoEnvironment = {
    getWorker: () => new Worker(URL.createObjectURL(new Blob([window.__monacoWorkers.editor], { type: 'text/javascript' })), { name: 'editor' }),
  };

  const post = (m) => window.webkit.messageHandlers.envEditor.postMessage(m);

  // ---------- VS Code's dotenv grammar ----------
  // Every line is looked at as vscode-textmate looks at it: with its "\n" added. A token is the innermost scope's name, or
  // none where the grammar names nothing. The three top patterns are tried in order at the line's start.
  const S = {
    comment: 'comment.line.dotenv', assign: 'keyword.operator.assignment.dotenv', num: 'constant.numeric.dotenv',
    value: 'property.value.dotenv', dq: 'string.quoted.double.dotenv', sq: 'string.quoted.single.dotenv',
    exp: 'keyword.key.export.dotenv', key: 'variable.key.dotenv', iBegin: 'keyword.interpolation.begin.dotenv',
    iVar: 'variable.interpolation.dotenv', iEnd: 'keyword.interpolation.end.dotenv', esc: 'constant.character.escape.dotenv',
  };
  const R = {
    fullComment: /^\s?(#.*$)\n/dm,
    numeric: /^([ \t]*(?:export[ \t]+)?[\w.-]+[ \t]*)(=)[ \t]*([+-]?[0-9](?:[0-9_]*[0-9])?(?:\.[0-9](?:[0-9_]*[0-9])?)?)[ \t]*(#.*)?$/dm,
    entry: /^\s?(.*?)\s?(\=)(.*)$/dm,
    keyPart: /(export\s)?(.*)/d,
    lineComment: /#.*$/gm,
    dq: /"(.*)"/gd,
    sq: /'(.*)'/g,
    interp: /(\$\{)(.*)(\})/gd,
    esc: /\\[nrtfb"'\\]|\\u[0123456789ABCDEF]{4}/g,
  };

  // Marks [from, to) of `out` (one scope per character, '' for none).
  const paint = (out, from, to, scope) => { for (let i = from; i < to; i++) out[i] = scope; };

  // The nested patterns of a capture, as TextMate runs them: from the left, at each place the one that starts first (the
  // earlier of the list when they start together).
  function scan(text, base, out, patterns, inherit) {
    let pos = 0;
    while (pos <= text.length) {
      let best = null;
      for (const p of patterns) {
        p.re.lastIndex = pos;
        const m = p.re.exec(text);
        if (m && (best === null || m.index < best.m.index)) best = { p, m };
      }
      if (!best || best.m[0].length === 0) break;
      const { p, m } = best;
      p.apply(m, base + m.index, out, inherit);
      pos = m.index + m[0].length;
    }
  }

  const escapes = (m, at, out) => paint(out, at, at + m[0].length, S.esc);
  const P_ESC = [{ re: R.esc, apply: escapes }];
  const P_INTERP = {
    re: R.interp,
    apply(m, at, out) {
      const [b, v, e] = m.indices.slice(1);
      paint(out, at + b[0] - m.index, at + b[1] - m.index, S.iBegin);
      paint(out, at + v[0] - m.index, at + v[1] - m.index, S.iVar);
      paint(out, at + e[0] - m.index, at + e[1] - m.index, S.iEnd);
    },
  };
  const P_DQ = {
    re: R.dq,
    apply(m, at, out) {
      paint(out, at, at + m[0].length, S.dq);
      const [from, to] = m.indices[1];
      // Inside the quotes: interpolation and escapes, the earlier first.
      scan(m[1], at + (from - m.index), out, [P_INTERP_IN_STRING, ...P_ESC], S.dq);
    },
  };
  // (inside a string the interpolation's parts keep their own scopes)
  const P_INTERP_IN_STRING = P_INTERP;
  const P_SQ = { re: R.sq, apply: (m, at, out) => paint(out, at, at + m[0].length, S.sq) };
  const P_COMMENT = { re: R.lineComment, apply: (m, at, out) => paint(out, at, at + m[0].length, S.comment) };
  const VALUE = [P_COMMENT, P_DQ, P_SQ, P_INTERP];

  // The key part: `(export\s)?(.*)` from the start of the capture.
  function key(text, at, out) {
    const m = R.keyPart.exec(text);
    if (!m) return;
    if (m[1]) paint(out, at + m.indices[1][0], at + m.indices[1][1], S.exp);
    if (m[2]) paint(out, at + m.indices[2][0], at + m.indices[2][1], S.key);
  }

  function tokenizeLine(line) {
    const s = line + '\n';
    const out = new Array(line.length).fill('');
    let m = R.fullComment.exec(s);
    if (m) {
      paint(out, m.indices[1][0], Math.min(m.indices[1][1], line.length), S.comment);
    } else if ((m = R.numeric.exec(s))) {
      const [k, eq, num, com] = m.indices.slice(1);
      key(s.slice(k[0], k[1]), k[0], out);
      paint(out, eq[0], eq[1], S.assign);
      paint(out, num[0], num[1], S.num);
      if (com) paint(out, com[0], Math.min(com[1], line.length), S.comment);
    } else if ((m = R.entry.exec(s))) {
      const [k, eq, val] = m.indices.slice(1);
      key(s.slice(k[0], k[1]), k[0], out);
      paint(out, eq[0], eq[1], S.assign);
      const end = Math.min(val[1], line.length);
      paint(out, val[0], end, S.value);
      scan(s.slice(val[0], end), val[0], out, VALUE, S.value);
    }
    const tokens = [];
    let last = null;
    for (let i = 0; i < out.length; i++) {
      if (out[i] !== last) { tokens.push({ startIndex: i, scopes: out[i] }); last = out[i]; }
    }
    if (!tokens.length || tokens[0].startIndex !== 0) tokens.unshift({ startIndex: 0, scopes: '' });
    return tokens;
  }

  const STATE = { clone: () => STATE, equals: (o) => o === STATE };

  // ---------- the editor ----------
  monaco.languages.register({ id: 'dotenv', extensions: ['.env'], filenames: ['.env', '.flaskenv'], aliases: ['Dotenv'] });
  // extensions/dotenv/language-configuration.json, as it is.
  monaco.languages.setLanguageConfiguration('dotenv', {
    comments: { lineComment: '#' },
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [{ open: '{', close: '}' }, { open: '[', close: ']' }, { open: '(', close: ')' }, { open: '"', close: '"' }, { open: "'", close: "'" }],
    surroundingPairs: [{ open: '{', close: '}' }, { open: '[', close: ']' }, { open: '(', close: ')' }, { open: '"', close: '"' }, { open: "'", close: "'" }],
  });
  monaco.languages.setTokensProvider('dotenv', {
    getInitialState: () => STATE,
    tokenize: (line) => ({ tokens: tokenizeLine(line), endState: STATE }),
  });
  monaco.editor.defineTheme('dark-2026', { base: 'vs-dark', inherit: true, rules: THEME.rules, colors: THEME.colors });

  const model = monaco.editor.createModel('', 'dotenv');
  // One line end in the editor; the app puts the file's own back (a paste is made to match).
  model.setEOL(monaco.editor.EndOfLineSequence.LF);
  const editor = monaco.editor.create(document.getElementById('ed'), {
    model,
    theme: 'dark-2026',
    automaticLayout: true,
    fixedOverflowWidgets: true,
    // Off, because each could change a value that was never touched:
    autoClosingBrackets: 'never', autoClosingQuotes: 'never', autoClosingOvertype: 'never', autoSurround: 'never',
    autoIndent: 'keep', formatOnType: false, formatOnPaste: false,
    quickSuggestions: false, suggestOnTriggerCharacters: false, wordBasedSuggestions: 'off', acceptSuggestionOnEnter: 'off',
    acceptSuggestionOnCommitCharacter: false, tabCompletion: 'off', snippetSuggestions: 'none', parameterHints: { enabled: false },
    inlineSuggest: { enabled: false }, suggest: { showWords: false },
    // Off, because nothing may leave the page or arrive in it:
    links: false, colorDecorators: false, dropIntoEditor: { enabled: false }, pasteAs: { enabled: false },
    // A copy is plain text only (no coloured HTML of a secret on the clipboard).
    copyWithSyntaxHighlighting: false,
    // The menu and the palette are off (see below); Turkish letters aren't flagged as look-alikes, as in the file editor.
    contextmenu: false,
    unicodeHighlight: { allowedLocales: { tr: true } },
  });

  // Every change is told at once, with the editor's version number: a text the app puts in knows which version it was meant for.
  let silent = false, loaded = false;
  const send = (ack) => post({ type: 'change', text: model.getValue(), version: model.getVersionId(), ack: !!ack });
  model.onDidChangeContent(() => { if (!silent) send(); });

  // Esc that nothing in the editor used (Find, a multi-cursor, a suggestion…) goes to the app, which leaves the field.
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && !e.defaultPrevented && !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey) post({ type: 'escape' });
  });
  // No command palette (its words would be English only) and no menu on a right click (Monaco's has no Turkish, the web view's
  // own is not VS Code's): Find stays, with every key.
  document.addEventListener('keydown', (e) => {
    if (e.key === 'F1' || ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'p')) { e.stopPropagation(); }
  }, true);
  document.addEventListener('contextmenu', (e) => e.preventDefault(), true);

  // Copy and cut go through the app, which puts them on the clipboard marked as a secret (so clipboard managers skip them);
  // Monaco's own paste meaning is kept: what was copied with nothing selected (whole lines) pastes above the cursor's line, and
  // one piece per cursor goes back one per cursor. Only while the editor has the keyboard (Find and Replace keep their own).
  let memo = null;
  const eolOf = (t) => t.replace(/\r\n?/g, '\n');
  function clip(cut) {
    const count = model.getLineCount();
    const sels = [...(editor.getSelections() || [])].sort((x, y) => monaco.Range.compareRangesUsingStarts(x, y));
    if (!sels.length) return;
    const full = sels.every((x) => x.isEmpty());
    let parts, edits = [];
    if (full) {
      // Whole lines; cursors on the same or touching lines make one run.
      const lines = [...new Set(sels.map((x) => x.positionLineNumber))].sort((x, y) => x - y);
      const runs = [];
      for (const ln of lines) {
        const last = runs[runs.length - 1];
        if (last && ln <= last[1] + 1) last[1] = ln; else runs.push([ln, ln]);
      }
      parts = runs.map(([x, y]) => model.getValueInRange(new monaco.Range(x, 1, y, model.getLineMaxColumn(y))));
      for (const [x, y] of runs) {
        edits.push({ range: y < count ? new monaco.Range(x, 1, y + 1, 1)
          : x > 1 ? new monaco.Range(x - 1, model.getLineMaxColumn(x - 1), y, model.getLineMaxColumn(y)) : new monaco.Range(1, 1, y, model.getLineMaxColumn(y)), text: '' });
      }
    } else {
      parts = sels.map((x) => model.getValueInRange(x));
      edits = sels.filter((x) => !x.isEmpty()).map((x) => ({ range: x, text: '' }));
    }
    const text = full ? parts.join('\n') + '\n' : parts.join('\n');
    memo = { text, fullLine: full && parts.length === 1, parts: parts.length > 1 ? parts : null };
    post({ type: 'copy', text });
    if (cut && !editor.getOption(monaco.editor.EditorOption.readOnly) && edits.length) editor.executeEdits('cut', edits);
  }
  for (const [name, cut] of [['copy', false], ['cut', true]]) {
    document.addEventListener(name, (e) => {
      if (!editor.hasTextFocus()) return;
      e.preventDefault(); e.stopPropagation(); clip(cut);
    }, true);
  }
  document.addEventListener('paste', (e) => {
    if (!editor.hasTextFocus() || !memo) return;
    const text = e.clipboardData && e.clipboardData.getData('text/plain');
    if (text == null || eolOf(text) !== eolOf(memo.text)) return;
    e.preventDefault(); e.stopPropagation();
    editor.trigger('keyboard', 'paste', { text, pasteOnNewLine: memo.fullLine, multicursorText: memo.parts });
  }, true);

  window.EnvEditor = {
    // The app puts text in (a file read again, a friend's change). Meant for the version `v` it last saw: if the editor has moved
    // on since (a letter typed), it refuses and tells its own text again. The cursor and undo stay (a full-range edit).
    setText(t, v) {
      if (v != null && v !== model.getVersionId()) { send(); post({ type: 'stale' }); return; }
      if (t === model.getValue()) { send(true); return; }
      silent = true;
      try {
        if (!loaded) model.setValue(t);
        else {
          model.pushStackElement();
          model.pushEditOperations(editor.getSelections(), [{ range: model.getFullModelRange(), text: t }], () => null);
          model.pushStackElement();
        }
      } finally { silent = false; }
      loaded = true;
      send(true);
    },
    // The text as it is now (the app asks before a save, a switch, a copy).
    flush: () => model.getValue(),
    setReadOnly: (r) => editor.updateOptions({ readOnly: !!r }),
    setLabel: (l) => editor.updateOptions({ ariaLabel: String(l) }),
    reveal: (line) => { editor.setPosition({ lineNumber: line, column: 1 }); editor.revealLineInCenter(line); editor.focus(); },
    focus: () => editor.focus(),
  };
  post({ type: 'ready' });
})();
