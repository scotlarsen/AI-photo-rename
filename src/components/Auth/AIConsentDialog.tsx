import { useState } from "react";

interface AIConsentDialogProps {
  onConsent: () => void;
  onDecline: () => void;
}

const AI_CONSENT_VERSION = "1.1";

export function AIConsentDialog({ onConsent, onDecline }: AIConsentDialogProps) {
  const [checked, setChecked] = useState(false);

  return (
    <div className="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
      <div className="bg-white rounded-xl shadow-2xl max-w-lg w-full mx-4 overflow-hidden">
        {/* Header */}
        <div className="bg-blue-600 px-6 py-4">
          <h2 className="text-xl font-bold text-white">
            AI Photo Processing Consent
          </h2>
        </div>

        {/* Content */}
        <div className="px-6 py-5">
          <div className="bg-amber-50 border border-amber-200 rounded-lg p-4 mb-4">
            <p className="text-sm text-amber-800 font-medium mb-2">
              Important: Please read before continuing
            </p>
            <p className="text-sm text-amber-700">
              This app uses AI (Google Gemini) to analyze your photos and
              generate descriptive filenames. Your photos will be sent to
              Google's servers for processing.
            </p>
          </div>

          <div className="space-y-3 text-sm text-gray-600">
            <p>
              By consenting, you acknowledge that:
            </p>
            <ul className="list-disc pl-5 space-y-2">
              <li>
                Your photos will be transmitted to Google's Gemini AI service
                for analysis
              </li>
              <li>
                Photos are processed to generate text descriptions only and are
                not permanently stored by the AI service
              </li>
              <li>
                <strong>Your photos are not used by Google to train or improve
                their AI models.</strong> We use Google's paid API, which
                excludes your data from model training per Google's API Terms
                of Service
              </li>
              <li>
                AI-generated descriptions are used solely for creating
                meaningful filenames
              </li>
              <li>
                You can review and edit all AI-generated names before they are
                applied
              </li>
            </ul>
          </div>

          {/* Consent checkbox */}
          <label className="flex items-start gap-3 mt-5 cursor-pointer">
            <input
              type="checkbox"
              checked={checked}
              onChange={(e) => setChecked(e.target.checked)}
              className="mt-0.5 w-5 h-5 rounded border-gray-300 text-blue-600 focus:ring-blue-500"
            />
            <span className="text-sm text-gray-700">
              I understand and consent to AI processing of my photos as
              described above (Consent version {AI_CONSENT_VERSION})
            </span>
          </label>
        </div>

        {/* Actions */}
        <div className="px-6 py-4 bg-gray-50 flex justify-end gap-3">
          <button
            onClick={onDecline}
            className="px-4 py-2 text-sm font-medium text-gray-700 border border-gray-300 rounded-md hover:bg-gray-100 transition-colors"
          >
            Decline
          </button>
          <button
            onClick={onConsent}
            disabled={!checked}
            className="px-4 py-2 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700 disabled:opacity-50 disabled:cursor-not-allowed transition-colors"
          >
            I Agree & Continue
          </button>
        </div>
      </div>
    </div>
  );
}

export { AI_CONSENT_VERSION };
