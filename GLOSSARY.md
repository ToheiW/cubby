# Lesson Asset & Prep Vault

A local-first desktop workspace for organizing reusable teaching plans, classroom materials, and digital assets into print-ready weekly prep packages.

## Language

**Theme**:
A top-level curriculum grouping used to organize **Lessons** and **Assets** (such as *The Senses*, *Weather & Seasons*, or *Christmas*). A **Theme** can contain many **Lessons** and **Assets**, and each can belong to zero, one, or multiple **Themes**.
_Avoid_: Unit, category

**Tag**:
A lightweight freeform label attached to **Lessons** and **Assets** to describe activity type or material focus (such as *Worksheet*, *Game*, *Craft*, or *Songs*), distinct from curriculum **Themes**.
_Avoid_: Label, keyword

**Lesson**:
A reusable teaching plan or activity that bundles learning aims, notes, **Props**, **Assets**, and **Asset Groups**, organized under **Themes** and **Tags**.
_Avoid_: Lesson Card

**Prop**:
A physical classroom item required to teach a **Lesson** (such as a tambourine or blindfolds). A **Prop** is a stateless requirement on the **Lesson**; checkable boxes appear only on the exported weekly checklist.
_Avoid_: Supply, classroom item, physical material

**Asset**:
A reusable teaching item stored in the **Vault**—either a digital file (PDF, Office document, image, audio clip, craft template) with optional notes, or a text-only note/activity idea—organized under **Themes** and **Tags**, that can exist standalone, belong to an **Asset Group**, be linked to one or more **Lessons**, or be scheduled directly on a **Timetable Week**.
_Avoid_: Attachment, resource, file, material

**Asset Group**:
A flat, reusable collection of **Assets** that belong together as a single unit (such as a multi-PDF craft template and its example photo), organized under **Themes** and **Tags** and reusable across **Lessons** and **Timetable Weeks**. Each **Asset** belongs to at most one **Asset Group**.
_Avoid_: Folder, pack, kit, stack, collection

**Vault**:
The single self-contained local folder on disk that holds the **Inbox**, **Schedule Template**, **Timetable Weeks**, **Prep Checklists**, **Print Profiles**, **Calendar Events**, and **Todos** along with all **Lessons**, **Themes**, **Tags**, **Props**, **Assets**, and **Asset Groups** for the application.
_Avoid_: Workspace, library, repository

**Paired Device**:
A secondary device, such as an iPhone, linked to a **Vault** for direct local peer-to-peer sync while holding its own complete local copy.
_Avoid_: Sync client, node, replica, remote

**Inbox**:
A staging area inside the **Vault** for newly captured files awaiting triage before they become organized **Assets**.
_Avoid_: Drop folder, intake queue, staging area, unassigned

**Bundle**:
An exported prep package assembled either from an ad-hoc selection of **Lessons** or from a **Timetable Week** (including its directly scheduled **Assets**, **Asset Groups**, and **Unscheduled Tray** items), bundled with notes, a weekly **Prop** checklist, and—when exported from the **Timetable**—a weekly schedule overview.
_Avoid_: Pack, weekly plan, export set

**Timetable**:
The weekly planning workspace in the **Vault** that displays **Timetable Weeks** as a visual grid of daily **Slots**, distinct from the school **Calendar**.
_Avoid_: Planner, weekly calendar

**Schedule Template**:
The editable default weekly structure of active weekdays, shared daily time rows, and per-weekday **Slot** labels and soft planning hints (such as *Circle Time*, *IB*, or *P.E. — no plan needed*) that untouched **Timetable Weeks** inherit.
_Avoid_: Master schedule, yearly schedule

**Timetable Week**:
A calendar week (starting Monday) persisted in the **Vault** containing its snapshotted **Slots**, week-only schedule overrides (such as days off, extra days, and row or **Slot** tweaks), optional week note, and **Unscheduled Tray**.
_Avoid_: Weekly plan, week schedule

**Slot**:
A single day-and-time cell within a **Schedule Template** or **Timetable Week** that carries a time, optional activity label, soft planning hint, optional freeform note, and zero or more scheduled **Lessons**, **Assets**, or **Asset Groups**.
_Avoid_: Period, block, cell

**Unscheduled Tray**:
A per-week holding area on a **Timetable Week** for **Lessons**, **Assets**, and **Asset Groups** intended for that week without an assigned **Slot**, included when exporting the week as a **Bundle**.
_Avoid_: Parking lot, backlog, staging area

**Print Profile**:
A reusable named set of printing options (such as paper size, copy count, color mode, and duplexing) stored in the **Vault** that **Assets** can inherit live—with optional per-**Asset** overrides—or that can be applied on the fly when printing.
_Avoid_: Print preset, printer profile

**Prep Step**:
A physical preparation action required for an **Asset** (such as *Print*, *Laminate*, *Cut*, or a custom step), stored as reusable defaults on the **Asset**—or opted out as no-prep—with optional per-**Timetable Week** adjustments.
_Avoid_: Task, todo, chore, action item

**Prep Checklist**:
The per-**Timetable Week** readiness view and completion record tracking which **Prep Steps** are done or remaining once per scheduled printable **Asset** across **Slots**, **Lessons**, **Asset Groups**, and the **Unscheduled Tray**.
_Avoid_: Prep list, print log, weekly tasks, status tracker

**Already Made**:
An explicit flag on a durable **Asset** indicating a physical copy (such as laminated and cut flashcards) is kept ready in the classroom, satisfying all **Prep Steps** across future **Timetable Weeks** until cleared.
_Avoid_: Reusable, in stock, permanently done

**Calendar**:
The date-based workspace in the **Vault** for tracking **Calendar Events** and non-prep **Todos** across weeks and months, separate from the weekly **Timetable**.
_Avoid_: Planner, schedule, agenda

**Calendar Event**:
A school occurrence anchored to a date or date range in the **Calendar** (such as a *Christmas Performance*, *Spirit Week*, or *Staff Meeting*) that represents something happening rather than a checkable item.
_Avoid_: Appointment, occasion, milestone, school event

**Todo**:
A checkable action item in the **Vault** for work outside weekly **Asset** **Prep Steps** (such as sending permission slips or ordering costumes), with an optional due date and an optional link to a **Calendar Event**.
_Avoid_: Task, reminder, chore, prep step

**Planning Chat**:
A teacher’s conversation with Cubby about lesson planning and preparation. Each **Planning Chat** has a selected model and keeps its history when the teacher switches models.
_Avoid_: Thread, session

**Planning Context**:
The details of the **Lesson**, **Slot**, **Asset** or **Timetable Week** a teacher is looking at when they ask for help in a **Planning Chat**.

**Temporary Preview**:
A generated resource that belongs to a **Planning Chat** until the chat is deleted. The teacher can review, print or share it without saving it as an **Asset**.
