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

**Lesson Reflection**:
A dated post-teaching note attached to a **Lesson**—and optionally linked to a **Class**—recording how the activity landed and what to tweak next time.
_Avoid_: Lesson note, post-mortem, debrief, review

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
An exported prep package assembled either from an ad-hoc selection of **Lessons** or from a **Timetable Week** (including its directly scheduled **Assets**, **Asset Groups**, and **Unscheduled Tray** items), pairing the packaged **Asset** files with a single unified printable PDF prep guide (covering **Lesson** and **Asset** reference sheets, a checkable weekly **Prop** checklist, and—when exported from the **Timetable**—a weekly schedule overview with read-only **Calendar Events**) while excluding personal planning and reflection state (**Prep Steps**, **Already Made**, **Todos**, and **Lesson Reflections**).
_Avoid_: Pack, weekly plan, export set

**Timetable**:
The planning workspace in the **Vault** that displays **Timetable Weeks** either as a weekly grid of **Slots** or focused on a single day, distinct from the school **Calendar**.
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

### Classroom

**Class**:
A group of **Students** taught together across one or more **Semesters** (such as *K2 Bears*), which can continue into the next school year or be archived when the teacher moves to a new group.
_Avoid_: Classroom, cohort, section, homeroom

**Class Pulse**:
A short, teacher-editable snapshot on a **Class** capturing its active curriculum **Theme**, current interests, pacing, emerging skills, and recent teaching takeaways—distilled from recent **Observations** and **Lesson Reflections**—to softly guide AI lesson planning.
_Avoid_: Class profile, teaching profile, class memory, AI summary

**Student**:
An individual child enrolled in a **Class**, with an active or archived status and an explicit opt-in consent flag for on-device face matching.
_Avoid_: Child, pupil, learner, kid

**Semester**:
A **Vault**-level school reporting period (two per school year, such as *2026–27 Fall*) used to organize **Photo Activities**, semester photo reports, and photo storage archiving across **Classes**.
_Avoid_: Term, quarter, academic period

**Learning Domain**:
A developmental or skill label attached to **Observations** (such as *Social*, *Fine Motor*, *Phonics*, or *Reading*), distinct from curriculum **Tags** on **Lessons** and **Assets**.
_Avoid_: Domain tag, skill tag, category

**Observation**:
A dated classroom note on a **Class** recording an observed moment—linked to one or more **Students** (or left whole-**Class**) and optional **Learning Domains**—surfaced in the **Daily Log**, **Coverage Radar**, and **Monthly Reports**.
_Avoid_: Field note, journal entry, log entry

**Daily Log**:
The chronological classroom workspace displaying **Observations**, the **Coverage Radar**, and waiting **Unsorted Notes** for the active **Class**.
_Avoid_: Feed, journal, stream

**Coverage Radar**:
A per-**Class** overview comparing each active **Student**'s **Observation** count against the **Class**'s target for the open reporting window (since their previous **Monthly Report** cutoff, or the last 30 days if none), surfacing children who need closer observation before report week.
_Avoid_: Observation tracker, coverage dashboard, balance meter

**Unsorted Note**:
A raw, unattributed classroom note captured quickly for later triage into one or more **Observations** (or dismissal), distinct from the file-staging **Inbox**.
_Avoid_: Observation inbox item, inbox note, draft note

**Quote**:
An **Observation** recording a **Student**'s verbatim spoken words, tracked via **Monthly Reports** so it is not reused across reports.
_Avoid_: Speech snippet, utterance

**Milestone**:
A flag on an **Observation** marking a notable developmental first or breakthrough.
_Avoid_: Achievement, badge

**Report Section**:
A configurable heading on a **Class** (such as *Overview*, *Social Skills*, *Motor Skills*, *Phonics*, or *Reading & Writing*) that maps one or more **Learning Domains** into structured sections for **Monthly Reports** according to the class level.
_Avoid_: Report template, rubric, section group

**Collation Group**:
A per-**Student** grouping of related **Observations** within a reporting window—either a chronological **Progression** (with a brief growth summary) or a collapsed **Duplicate Cluster**—that keeps all underlying **Observations** intact.
_Avoid_: Merged note, observation bundle

**Monthly Report**:
A **Student**'s written narrative report covering an explicit date window—from the end of the previous report to the current cutoff date—drafted from collated **Observations** under the **Class**'s **Report Sections**.
_Avoid_: Narrative report, progress report, monthly summary

**Report Studio**:
The desktop workspace for collating a **Student**'s **Observations** into **Report Sections** and **Collation Groups**, flagging previously used **Quotes**, and drafting **Monthly Reports**.
_Avoid_: Report editor, report writer, narrative workspace

**Photo Activity**:
A dated classroom event scoped to a **Class** and **Semester** with an optional fixed category (*English*, *IB*, or *Art*), tracking which **Students** have been photographed.
_Avoid_: Album, shoot, event

**Activity Roster**:
The snapshot of **Students** attached to one **Photo Activity**, carrying one manual photo count per **Student** (a **Student** is *photographed* when their count is above zero; tags never raise the count automatically).
_Avoid_: Attendance list, attendees

**Classroom Photo**:
A managed photograph stored inside the **Vault** separately from curriculum **Assets** and the **Inbox**, belonging either to one **Photo Activity** or held unassigned until filed.
_Avoid_: Asset photo, picture, snapshot

**Offloaded Photo**:
A **Classroom Photo** from an archived **Semester** whose local image file has been removed from a **Paired Device** (or skipped during sync) to save space while the original remains in the MacBook **Vault** and can be re-downloaded over LAN.
_Avoid_: Evicted blob, ghost photo

**Pruned Photo**:
A **Classroom Photo** from an archived **Semester** whose raw image file has been intentionally removed from the MacBook **Vault** (typically after exporting an external archive) while preserving its metadata, **Activity Roster** counts, **Photo Tags**, and **Photo Report Selections** across devices.
_Avoid_: Deleted photo, purged record

**Photo Tag**:
A link marking a **Student** in a **Classroom Photo**, optionally bound to a detected face region with provenance tracking, distinct from curriculum **Tags**.
_Avoid_: Label, face label

**Reference Gallery**:
The deduplicated, capped collection of **Face References** (accepted face tags and managed **Enrolment Faces**) for an opted-in **Student**, synced as image/box pointers while raw face embedding vectors stay strictly in the device-local face cache.
_Avoid_: Training set, face profile, biometric model

**Photo Report Selection**:
A **Classroom Photo** chosen for a **Student**'s semester photo report, where a report is *Ready* once it holds two **Photo Activities** from different categories with two or three selected photos each, and *Done* upon manual sign-off.
_Avoid_: Shortlist, export pick, report photo
