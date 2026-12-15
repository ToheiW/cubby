# Gemini chat on iPhone

Status: resolved

## Sending a message

Clear the text and attachments immediately when Cubby accepts Send. Keep the sent message in the conversation. If sending fails before Gemini responds, restore the original text and attachments for retry when the composer is empty. If the teacher has started another draft, preserve it and keep the failed message available for retry. A response must never clear a newer draft.

## Model picker

Fetch models with the teacher's Gemini API key. Show models compatible with Cubby's chat and tool calling. Cache the list for offline browsing. Show friendly names in the picker and use the original model IDs for requests.

Generate a friendly name automatically for each model. Let the teacher override it with a nickname. Keep the original model ID visible in model details.

## Model selection

Remember the selected model for each conversation across app restarts. New chats inherit the most recently selected model. Switching models in an existing conversation preserves its history.

## Chat header

Show the active model's friendly name and a chevron in the chat header. Tapping it opens a native iOS sheet with a checkmark beside the active model and actions to rename models and refresh the list.

## Unavailable models

If the selected model is confirmed unavailable, show a tappable “Model unavailable” warning that opens the picker. Preserve the conversation and unsent draft. Require the teacher to select a replacement before sending. A temporary network failure does not make a model unavailable.
