import 'package:flutter/material.dart';

import '../../rust/api/document.dart' as doc;
import '../../rust/api/text_ops.dart' as text;
import '../../session.dart';
import '../common.dart';

/// Find and replace across the document's text.
///
/// The engine's search is linear-time by construction: a user-supplied pattern
/// cannot hang the editor through catastrophic backtracking.
class SearchPanel extends StatefulWidget {
  const SearchPanel({
    super.key,
    required this.session,
    required this.onGoToPage,
    this.onSearch,
  });

  final PdfSession session;
  final ValueChanged<int> onGoToPage;

  /// Hand the search up to the editor when this panel closes.
  ///
  /// The whole query, not just its text, and the offset stepping has reached:
  /// this panel covers the page, so walking through matches one at a time
  /// belongs to the bar the editor keeps above the document. Handing over the
  /// cursor is what lets that bar carry on from here rather than start again.
  /// An empty pattern clears it.
  final void Function(text.TitanSearchQuery query, int cursor, int count)?
  onSearch;

  @override
  State<SearchPanel> createState() => _SearchPanelState();
}

class _SearchPanelState extends State<SearchPanel> {
  final _query = TextEditingController();
  final _replacement = TextEditingController();
  bool _caseSensitive = false;
  bool _wholeWord = false;
  bool _regex = false;
  List<text.TitanMatch> _matches = const [];
  int _count = 0;

  text.TitanSearchQuery get _search => text.TitanSearchQuery(
    pattern: _query.text,
    caseSensitive: _caseSensitive,
    wholeWord: _wholeWord,
    regex: _regex,
  );

  void _run() {
    if (_query.text.isEmpty) {
      widget.onSearch?.call(_search, 0, 0);
      setState(() {
        _matches = const [];
        _count = 0;
      });
      return;
    }
    final matches = guardSync(
      context,
      () => text.findAll(
        id: widget.session.id,
        query: _search,
        limit: 500,
      ),
    );
    final count = guardSync(
      context,
      () => text.countMatches(id: widget.session.id, query: _search),
    );
    setState(() {
      _matches = matches ?? const [];
      _count = count ?? 0;
    });
    // Running a search is as deliberate as tapping one of its results, so the
    // marks survive this panel closing either way.
    widget.onSearch?.call(_search, 0, count ?? 0);
  }

  /// Which page an offset falls on, using each page's text range.
  int _pageOf(int offset) {
    for (var index = 0; index < widget.session.pageCount; index++) {
      final page = widget.session.page(index);
      if (offset >= page.textStart && offset < page.textEnd) return index;
    }
    return 0;
  }

  @override
  void dispose() {
    _query.dispose();
    _replacement.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Find & replace')),
      body: Column(
        children: [
          Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              children: [
                TextField(
                  controller: _query,
                  autofocus: true,
                  decoration: const InputDecoration(
                    labelText: 'Find',
                    prefixIcon: Icon(Icons.search),
                  ),
                  onChanged: (_) => _run(),
                ),
                const SizedBox(height: 8),
                TextField(
                  controller: _replacement,
                  decoration: const InputDecoration(
                    labelText: 'Replace with',
                    prefixIcon: Icon(Icons.find_replace),
                  ),
                ),
                const SizedBox(height: 8),
                Wrap(
                  spacing: 8,
                  children: [
                    FilterChip(
                      label: const Text('Aa'),
                      selected: _caseSensitive,
                      onSelected: (value) {
                        setState(() => _caseSensitive = value);
                        _run();
                      },
                    ),
                    FilterChip(
                      label: const Text('Whole word'),
                      selected: _wholeWord,
                      onSelected: (value) {
                        setState(() => _wholeWord = value);
                        _run();
                      },
                    ),
                    FilterChip(
                      label: const Text('.*'),
                      selected: _regex,
                      onSelected: (value) {
                        setState(() => _regex = value);
                        _run();
                      },
                    ),
                    ActionChip(
                      avatar: const Icon(Icons.done_all, size: 18),
                      label: const Text('Replace all'),
                      onPressed: _matches.isEmpty ? null : _replaceAll,
                    ),
                  ],
                ),
              ],
            ),
          ),
          if (_query.text.isNotEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 8, 0),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      _count == 1 ? '1 match' : '$_count matches',
                    ),
                  ),
                  if (_count > 0)
                    const Text(
                      'Tap one, then step with the arrows over the page',
                      style: TextStyle(fontSize: 11),
                    ),
                ],
              ),
            ),
          const Divider(),
          Expanded(
            child: _matches.isEmpty
                ? const EmptyState('No matches.', icon: Icons.search_off)
                : ListView.builder(
                    itemCount: _matches.length,
                    itemBuilder: (context, index) {
                      final match = _matches[index];
                      final page = _pageOf(match.start);
                      return ListTile(
                        dense: true,
                        leading: Text('${page + 1}'),
                        title: Text(
                          doc.textRange(
                            id: widget.session.id,
                            start: (match.start - 24).clamp(0, match.start),
                            end: match.end + 24,
                          ).replaceAll('\n', ' '),
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        onTap: () {
                          widget.onSearch?.call(_search, match.end, _count);
                          widget.onGoToPage(page);
                          Navigator.pop(context);
                        },
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }

  Future<void> _replaceAll() async {
    if (!await confirm(
      context,
      title: 'Replace all?',
      message: '$_count matches will be replaced.',
      confirmLabel: 'Replace',
    )) {
      return;
    }
    if (!mounted) return;
    final replaced = guardSync(
      context,
      () => text.replaceAll(
        id: widget.session.id,
        query: _search,
        replacement: _replacement.text,
      ),
    );
    if (replaced != null) {
      widget.session.invalidate();
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Replaced $replaced')));
      }
    }
    _run();
  }
}
