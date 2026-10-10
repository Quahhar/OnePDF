import 'package:flutter/material.dart';

import 'catalog.dart';
import 'i18n.dart';
import 'opener.dart';
import 'shell.dart';
import 'widgets.dart';
import 'writer_screen.dart';

/// Every job OnePDF does, by what a person wants done: the web's tool pages.
class ToolsTab extends StatelessWidget {
  const ToolsTab({super.key});

  void _run(BuildContext context, ToolJob job) {
    if (job.input == Input.none) {
      Navigator.of(context).push(
        MaterialPageRoute(builder: (_) => const WriterScreen()),
      );
      return;
    }
    Opener.runJob(context, job);
  }

  @override
  Widget build(BuildContext context) {
    return CustomScrollView(
      slivers: [
        SliverToBoxAdapter(child: ShellHeader(title: t('All tools'))),
        SliverPadding(
          padding: const EdgeInsets.fromLTRB(16, 8, 16, 32),
          sliver: SliverList.list(
            children: [
              TileGrid(
                children: [
                  for (final job in featuredJobs)
                    RowTile(
                      icon: job.icon,
                      label: job.label,
                      onTap: () => _run(context, job),
                    ),
                ],
              ),
              for (final category in ToolCategory.values) ...[
                SectionLabel(category.label),
                TileGrid(
                  children: [
                    for (final job in toolJobs.where((j) => j.category == category))
                      RowTile(
                        icon: job.icon,
                        label: job.label,
                        onTap: () => _run(context, job),
                      ),
                  ],
                ),
              ],
            ],
          ),
        ),
      ],
    );
  }
}
