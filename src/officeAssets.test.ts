import { screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import { renderLibraryApp as renderApp } from './test/testVaultHarness';

describe('Office Assets — Classification, Filtering, Format Badges & Cover Eligibility', () => {
  it('renders Office filter pill after PDF, filters with Themes/Tags/Unused/search, and displays format-specific badges and icons across Grid, List, Picker, and Inspector', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'OfficeFilterVault',
      seed: {
        themes: [
          { key: 'literacy', name: 'Literacy', icon: 'book', color: 'blue' },
          { key: 'math', name: 'Math', icon: 'calculator', color: 'emerald' },
        ],
        lessons: [{ key: 'reading', title: 'Reading Circle', themeKeys: ['literacy'] }],
        fileAssets: [
          {
            key: 'docx',
            filename: 'Worksheet.DOCX',
            title: 'Reading Worksheet',
            themeKeys: ['literacy'],
            tagNames: ['Worksheet'],
            lessonKey: 'reading',
          },
          {
            key: 'doc',
            filename: 'legacy.doc',
            title: 'Legacy Handout',
            themeKeys: ['literacy'],
            tagNames: ['Handout'],
          },
          {
            key: 'pptx',
            filename: 'Story.Pptx',
            title: 'Story Deck',
            themeKeys: ['literacy'],
            tagNames: ['Slides'],
          },
          {
            key: 'ppt',
            filename: 'Review.PPT',
            title: 'Legacy Slides',
            themeKeys: ['math'],
            tagNames: ['Slides'],
          },
          {
            key: 'xlsx',
            filename: 'Tracker.xlsx',
            title: 'Progress Tracker',
            themeKeys: ['math'],
            tagNames: ['Tracker'],
          },
          {
            key: 'xls',
            filename: 'Grades.XLS',
            title: 'Legacy Sheet',
            themeKeys: ['math'],
            tagNames: ['Tracker'],
          },
          {
            key: 'pdf',
            filename: 'guide.pdf',
            title: 'Teacher Guide',
            themeKeys: ['literacy'],
          },
          {
            key: 'rtf',
            filename: 'notes.rtf',
            title: 'RTF Notes',
            themeKeys: ['literacy'],
          },
          {
            key: 'csv',
            filename: 'roster.csv',
            title: 'Class Roster',
            themeKeys: ['math'],
          },
        ],
      },
    });

    // Backend classified all 6 Office formats as 'office' and kept .rtf/.csv as 'other'
    for (const key of ['docx', 'doc', 'pptx', 'ppt', 'xlsx', 'xls'] as const) {
      expect(ctx.assets[key].kind).toBe('office');
    }
    expect(ctx.assets.rtf.kind).toBe('other');
    expect(ctx.assets.csv.kind).toBe('other');

    // Switch to Assets tab
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    const grid = await screen.findByTestId('asset-grid');

    // Filter bar renders compact Type dropdown with Office option right after PDF
    const filterBar = screen.getByTestId('asset-filter-bar');
    const kindTrigger = within(filterBar).getByRole('button', { name: /asset kind/i });
    expect(kindTrigger).toHaveTextContent('Type');
    expect(kindTrigger).toHaveAttribute('aria-expanded', 'false');
    await user.click(kindTrigger);
    expect(kindTrigger).toHaveAttribute('aria-expanded', 'true');
    const kindMenu = within(filterBar).getByRole('menu', { name: /asset kind/i });
    const kindButtons = within(kindMenu)
      .getAllByRole('menuitemradio')
      .map((btn) => btn.textContent?.trim());
    expect(kindButtons).toEqual(['All', 'Groups', 'PDF', 'Office', 'Image', 'Audio', 'Text', 'Other']);
    await user.keyboard('{Escape}');
    expect(kindTrigger).toHaveAttribute('aria-expanded', 'false');

    // Format-specific badges and distinct Word/PowerPoint/Excel color-coded icons in Grid
    const expectedCards: Array<{
      key: 'docx' | 'doc' | 'pptx' | 'ppt' | 'xlsx' | 'xls';
      badge: string;
      format: 'word' | 'powerpoint' | 'excel';
    }> = [
      { key: 'docx', badge: 'DOCX', format: 'word' },
      { key: 'doc', badge: 'DOC', format: 'word' },
      { key: 'pptx', badge: 'PPTX', format: 'powerpoint' },
      { key: 'ppt', badge: 'PPT', format: 'powerpoint' },
      { key: 'xlsx', badge: 'XLSX', format: 'excel' },
      { key: 'xls', badge: 'XLS', format: 'excel' },
    ];

    for (const { key, badge, format } of expectedCards) {
      const card = within(grid).getByTestId(`asset-card-${ctx.assets[key].id}`);
      expect(within(card).getByText(badge)).toBeInTheDocument();
      expect(card.querySelector(`[data-office-format="${format}"]`)).not.toBeNull();
    }

    // Non-Office .rtf still shows generic File badge
    const rtfCard = within(grid).getByTestId(`asset-card-${ctx.assets.rtf.id}`);
    expect(within(rtfCard).getByText('File')).toBeInTheDocument();

    // Filter by Office via Type dropdown -> shows only the 6 Office Assets and updates trigger label
    await user.click(kindTrigger);
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset kind/i })).getByRole(
        'menuitemradio',
        { name: /^office$/i }
      )
    );
    expect(kindTrigger).toHaveTextContent('Office');
    await waitFor(() => {
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.pdf.id}`)).not.toBeInTheDocument();
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.rtf.id}`)).not.toBeInTheDocument();
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.csv.id}`)).not.toBeInTheDocument();
    });
    expect(within(grid).getByTestId(`asset-card-${ctx.assets.docx.id}`)).toBeInTheDocument();
    expect(within(grid).getByTestId(`asset-card-${ctx.assets.pptx.id}`)).toBeInTheDocument();
    expect(within(grid).getByTestId(`asset-card-${ctx.assets.xlsx.id}`)).toBeInTheDocument();

    // Combine Office with Theme (Literacy) + Unused -> hides linked Reading Worksheet, shows Legacy Handout & Story Deck
    const nav = screen.getByRole('navigation');
    await user.click(within(nav).getByRole('button', { name: /^literacy$/i }));
    await user.click(within(filterBar).getByRole('button', { name: /^unused$/i }));
    await waitFor(() => {
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.docx.id}`)).not.toBeInTheDocument();
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.xlsx.id}`)).not.toBeInTheDocument();
    });
    expect(within(grid).getByTestId(`asset-card-${ctx.assets.doc.id}`)).toBeInTheDocument();
    expect(within(grid).getByTestId(`asset-card-${ctx.assets.pptx.id}`)).toBeInTheDocument();

    // Combine with Tag (#Slides) via searchable Tags popover -> narrows to Story Deck only
    await user.click(within(filterBar).getByRole('button', { name: /^tags/i }));
    await user.click(
      within(within(filterBar).getByRole('menu', { name: /asset tags/i })).getByRole(
        'menuitemcheckbox',
        { name: /slides/i }
      )
    );
    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(within(grid).queryByTestId(`asset-card-${ctx.assets.doc.id}`)).not.toBeInTheDocument();
    });
    expect(within(grid).getByTestId(`asset-card-${ctx.assets.pptx.id}`)).toBeInTheDocument();

    // Clear filters -> restores Literacy items including PDF & RTF
    await user.click(within(filterBar).getByRole('button', { name: /clear filters/i }));
    await waitFor(() => {
      expect(within(grid).getByTestId(`asset-card-${ctx.assets.pdf.id}`)).toBeInTheDocument();
      expect(within(grid).getByTestId(`asset-card-${ctx.assets.rtf.id}`)).toBeInTheDocument();
    });

    // Switch to List view -> standalone Office rows show format badges
    await user.click(screen.getByRole('button', { name: /list view/i }));
    const list = await screen.findByTestId('asset-list');
    const docxRow = within(list).getByTestId(`asset-row-${ctx.assets.docx.id}`);
    expect(within(docxRow).getByText('DOCX')).toBeInTheDocument();
    expect(docxRow.querySelector('[data-office-format="word"]')).not.toBeNull();
    const pptxRow = within(list).getByTestId(`asset-row-${ctx.assets.pptx.id}`);
    expect(within(pptxRow).getByText('PPTX')).toBeInTheDocument();
    expect(pptxRow.querySelector('[data-office-format="powerpoint"]')).not.toBeNull();

    // Inspect an Office Asset -> header pill shows PPTX
    await user.click(within(pptxRow).getByRole('button', { name: /inspect story deck/i }));
    const drawer = await screen.findByTestId('asset-inspector-drawer');
    expect(within(drawer).getByText('PPTX')).toBeInTheDocument();
    await user.click(within(drawer).getByRole('button', { name: /close asset inspector/i }));

    // Open Lesson detail -> Link Existing Asset modal shows Office pill right after PDF and filters to Office items
    await user.click(screen.getByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Reading Circle'));
    await user.click(await screen.findByRole('button', { name: /link existing asset/i }));

    const linkDialog = await screen.findByRole('dialog', { name: /link existing assets/i });
    const modalKindTrigger = within(linkDialog).getByRole('button', { name: /asset kind/i });
    await user.click(modalKindTrigger);
    const modalKindMenu = within(linkDialog).getByRole('menu', { name: /asset kind/i });
    const modalKindButtons = within(modalKindMenu)
      .getAllByRole('menuitemradio')
      .map((btn) => btn.textContent?.trim());
    expect(modalKindButtons).toEqual([
      'All',
      'Groups',
      'PDF',
      'Office',
      'Image',
      'Audio',
      'Text',
      'Other',
    ]);

    await user.click(within(modalKindMenu).getByRole('menuitemradio', { name: /^office$/i }));
    await waitFor(() => {
      expect(
        within(linkDialog).queryByTestId(`link-asset-row-${ctx.assets.pdf.id}`)
      ).not.toBeInTheDocument();
      expect(
        within(linkDialog).queryByTestId(`link-asset-row-${ctx.assets.rtf.id}`)
      ).not.toBeInTheDocument();
    });
    expect(
      within(linkDialog).getByTestId(`link-asset-row-${ctx.assets.pptx.id}`)
    ).toBeInTheDocument();

    // Combine Office filter with search inside picker modal
    const modalSearch = within(linkDialog).getByRole('searchbox', { name: /search assets/i });
    await user.type(modalSearch, 'Story');
    await waitFor(() => {
      expect(
        within(linkDialog).queryByTestId(`link-asset-row-${ctx.assets.doc.id}`)
      ).not.toBeInTheDocument();
    });
    expect(
      within(linkDialog).getByTestId(`link-asset-row-${ctx.assets.pptx.id}`)
    ).toBeInTheDocument();
  });

  it('treats Office Assets as visual covers on Lessons and Asset Groups, participates in 2x2 collages, and inherits Office cover on New Lesson creation', async () => {
    const user = userEvent.setup();
    const ctx = await renderApp(App, {
      vaultName: 'OfficeCoverUiVault',
      seed: {
        themes: [{ key: 'science', name: 'Science', icon: 'flask', color: 'sky' }],
        lessons: [{ key: 'weather', title: 'Weather Slides', themeKeys: ['science'] }],
        fileAssets: [
          { key: 'audio', filename: 'wind.mp3', title: 'Wind Audio', lessonKey: 'weather' },
          {
            key: 'pptx',
            filename: 'weather.pptx',
            title: 'Weather Deck',
            themeKeys: ['science'],
            lessonKey: 'weather',
          },
          {
            key: 'docx',
            filename: 'clouds.docx',
            title: 'Clouds Worksheet',
            themeKeys: ['science'],
            lessonKey: 'weather',
          },
          {
            key: 'rtf',
            filename: 'script.rtf',
            title: 'Teacher Script',
            themeKeys: ['science'],
            lessonKey: 'weather',
          },
          {
            key: 'xlsx',
            filename: 'rain_chart.xlsx',
            title: 'Rain Chart',
            themeKeys: ['science'],
          },
          {
            key: 'doc',
            filename: 'vocab.doc',
            title: 'Vocab Sheet',
            themeKeys: ['science'],
          },
        ],
      },
    });

    // Open Lesson detail -> Weather Deck (first visual Office asset) is auto-selected as Cover
    await user.click(await screen.findByRole('tab', { name: /^lessons$/i }));
    await user.click(await screen.findByText('Weather Slides'));
    const pptxTile = await screen.findByTestId(`asset-tile-${ctx.assets.pptx.id}`);
    expect(within(pptxTile).getByText(/^cover$/i)).toBeInTheDocument();

    // Clouds Worksheet tile exposes Set as Cover; Teacher Script (.rtf) does NOT
    const docxTile = screen.getByTestId(`asset-tile-${ctx.assets.docx.id}`);
    expect(
      within(docxTile).getByRole('button', { name: /set clouds worksheet as cover/i })
    ).toBeInTheDocument();
    const rtfTile = screen.getByTestId(`asset-tile-${ctx.assets.rtf.id}`);
    expect(
      within(rtfTile).queryByRole('button', { name: /set teacher script as cover/i })
    ).not.toBeInTheDocument();

    // Inspect Clouds Worksheet -> click Set as Cover -> becomes Current Cover
    await user.click(within(docxTile).getByRole('button', { name: /preview clouds worksheet/i }));
    const inspector = await screen.findByTestId('asset-inspector-drawer');
    await user.click(within(inspector).getByRole('button', { name: /^set as cover$/i }));
    expect(await within(inspector).findByText(/^current cover$/i)).toBeInTheDocument();
    await user.click(within(inspector).getByRole('button', { name: /close asset inspector/i }));

    // Return to library and switch to Assets tab: group Rain Chart (.xlsx) + Vocab Sheet (.doc)
    await user.click(screen.getByRole('button', { name: /back to/i }));
    await user.click(await screen.findByRole('tab', { name: /^assets$/i }));
    await screen.findByTestId(`asset-card-${ctx.assets.xlsx.id}`);
    await user.click(screen.getByRole('checkbox', { name: /select rain chart/i }));
    await user.click(screen.getByRole('checkbox', { name: /select vocab sheet/i }));

    const selectionBar = await screen.findByTestId('asset-selection-bar');
    await user.click(within(selectionBar).getByRole('button', { name: /^group$/i }));

    // Asset Group Inspector shows both Office members with format badges and Set cover buttons
    const groupDrawer = await screen.findByTestId('asset-group-inspector-drawer');
    const xlsxMember = within(groupDrawer).getByTestId(`group-member-item-${ctx.assets.xlsx.id}`);
    const docMember = within(groupDrawer).getByTestId(`group-member-item-${ctx.assets.doc.id}`);
    expect(within(xlsxMember).getByText('XLSX')).toBeInTheDocument();
    expect(within(docMember).getByText('DOC')).toBeInTheDocument();
    expect(
      within(xlsxMember).getByRole('button', { name: /set rain chart as cover/i })
    ).toBeInTheDocument();
    expect(
      within(docMember).getByRole('button', { name: /set vocab sheet as cover/i })
    ).toBeInTheDocument();

    // Close Group Inspector -> Asset Group card in Grid renders a 2-cell visual collage with both Office members
    await user.click(within(groupDrawer).getByRole('button', { name: /close asset group inspector/i }));
    const grid = await screen.findByTestId('asset-grid');
    const groupCard = grid.querySelector('[data-testid^="asset-group-card-"]') as HTMLElement;
    expect(groupCard).not.toBeNull();
    expect(groupCard.querySelector('[data-office-format="excel"]')).not.toBeNull();
    expect(groupCard.querySelector('[data-office-format="word"]')).not.toBeNull();

    // Set explicit cover inside Group Inspector and verify Cover indicator updates
    await user.click(within(groupCard).getByRole('button', { name: /inspect untitled group/i }));
    const reopenedGroup = await screen.findByTestId('asset-group-inspector-drawer');
    const docMemberAgain = within(reopenedGroup).getByTestId(`group-member-item-${ctx.assets.doc.id}`);
    await user.click(within(docMemberAgain).getByRole('button', { name: /set vocab sheet as cover/i }));
    expect(
      await within(docMemberAgain).findByRole('button', { name: /clear cover for vocab sheet/i })
    ).toBeInTheDocument();
    await user.click(
      within(reopenedGroup).getByRole('button', { name: /close asset group inspector/i })
    );

    // Create a new Lesson from a selected standalone Office Asset -> inherits it as initial cover
    await user.click(screen.getByRole('checkbox', { name: /select weather deck/i }));
    const bar = await screen.findByTestId('asset-selection-bar');
    await user.click(within(bar).getByRole('button', { name: /create lesson/i }));

    // Navigates into the newly created Lesson with Weather Deck as active Cover
    const newDeckTile = await screen.findByTestId(`asset-tile-${ctx.assets.pptx.id}`);
    expect(within(newDeckTile).getByText(/^cover$/i)).toBeInTheDocument();
  });
});
